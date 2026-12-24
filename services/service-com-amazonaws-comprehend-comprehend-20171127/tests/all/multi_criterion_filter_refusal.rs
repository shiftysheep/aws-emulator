// SPDX-License-Identifier: CC0-1.0

//! How every analysis-job listing refuses a `Filter` that sets more than one
//! criterion: `List*DetectionJobs`.
//!
//! THE RULE, asserted over a SET of operations, member combinations and values rather
//! than over one call: every family's job filter carries the same cardinality rule on
//! its `Filter` member — "You can filter jobs on their name, status, or the date and
//! time that they were submitted. You can only set one filter at a time." — and a
//! request that sets more than one of those criteria is refused with HTTP 400,
//! `InvalidRequestException` and ONE fixed sentence, whichever members were combined,
//! whichever values they carried, whichever family was asked and whatever the jobs
//! the store holds are doing. `InvalidFilterException` is left for a filter whose
//! VALUES the operation cannot filter on.
//!
//! `analysis_job_listing.rs` owns the selection, ordering and paging half of the same
//! family-parametrised rule; this suite is the refusal half, and the only place every
//! implemented family's refusal is compared against the same sentence.

// `std::thread::sleep`, not `tokio::time::sleep`: the workspace's shared `tokio`
// carries no `time` feature, so there is no timer driver. It is safe here only
// because every call below is awaited sequentially on a current-thread runtime with
// nothing in the background.
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_comprehend_comprehend_20171127::ops::types::JOB_STATUS_VALUES;

use crate::comprehend_client::{error_code, error_message, Comprehend};

/// The sentence Amazon Comprehend refuses an over-specified job filter with.
///
/// Entirely fixed text for this error class: it states the rule the `Filter` member
/// documents, so nothing of the request — no member name, no value, no count — is
/// interpolated into it. Written out here rather than imported from the crate, so the
/// suite pins the service's wording instead of whatever the code currently believes.
pub const MULTI_CRITERION_FILTER_MESSAGE: &str =
    "Filters, if specified, must specify exactly 1 filter.";

/// Every `List*DetectionJobs` whose handler is implemented. Each models the same four
/// errors — `InternalServerException`, `InvalidFilterException`,
/// `InvalidRequestException`, `TooManyRequestsException` — and takes a filter shape
/// declaring the same four members, so the rule holds for each.
const LIST_OPERATIONS: &[&str] = &[
    "ListKeyPhrasesDetectionJobs",
    "ListSentimentDetectionJobs",
    "ListTargetedSentimentDetectionJobs",
    "ListEntitiesDetectionJobs",
    "ListDominantLanguageDetectionJobs",
    "ListDocumentClassificationJobs",
    "ListPiiEntitiesDetectionJobs",
];

/// The criteria every family's `*JobFilter` declares, in the order its documentation
/// names them ("their name, status, or the date and time that they were submitted").
const FILTER_MEMBERS: [&str; 4] = [
    "JobName",
    "JobStatus",
    "SubmitTimeBefore",
    "SubmitTimeAfter",
];

/// A timestamp no job of this suite is submitted at or after (2100-01-01T00:00:00Z).
const FAR_FUTURE: f64 = 4_102_444_800_f64;

/// The bucket and role every submission below names. No object storage is mounted, so
/// a run finds nothing to read — this suite is about the refusal, not the run.
const BUCKET: &str = "multi-criterion-filter-bucket";
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/ComprehendRole";

/// Longest [`settled_status`] waits for the clock to owe a job its terminal status. A
/// job walks two phase spans to a terminal status; this leaves ample head-room on a
/// loaded machine.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(30);

/// How long the poll loop pauses between two reads of a job's status.
const POLL_INTERVAL: Duration = Duration::from_millis(40);

/// The statuses a job never leaves, out of the modelled `JobStatus` values
/// (`JOB_STATUS_VALUES`): `COMPLETED` and `FAILED` end a run and `STOPPED` ends a
/// cancellation.
const TERMINAL_STATUSES: &[&str] = &["COMPLETED", "FAILED", "STOPPED"];

/// A value for `member`, varied by `variant` so the table's rows do not all carry the
/// same filter: the rule is about HOW MANY criteria are set, never about which values
/// they hold.
fn member_value(member: &str, variant: usize) -> Value {
    match member {
        "JobName" => json!(format!("multi-criterion-subject-{variant}")),
        // Every modelled `JobStatus`, cycled over the table's rows.
        "JobStatus" => json!(JOB_STATUS_VALUES[variant % JOB_STATUS_VALUES.len()]),
        "SubmitTimeBefore" => json!(if variant.is_multiple_of(2) { FAR_FUTURE } else { 0.0 }),
        _ => json!(if variant.is_multiple_of(2) { 0.0 } else { FAR_FUTURE }),
    }
}

/// The filter naming the members `selected` picks out of [`FILTER_MEMBERS`], one bit
/// per member.
fn filter_of(selected: usize, variant: usize) -> Value {
    let mut filter = serde_json::Map::new();
    for (index, member) in FILTER_MEMBERS.iter().enumerate() {
        if selected & (1 << index) != 0 {
            filter.insert((*member).to_string(), member_value(member, variant + index));
        }
    }
    Value::Object(filter)
}

/// The members `selected` picks out, for a case name.
fn names_of(selected: usize) -> String {
    FILTER_MEMBERS
        .iter()
        .enumerate()
        .filter(|(index, _)| selected & (1 << index) != 0)
        .map(|(_, member)| *member)
        .collect::<Vec<_>>()
        .join("+")
}

/// The status, error code and message `operation` answers `filter` with.
async fn refusal(comprehend: &Comprehend, operation: &str, filter: &Value) -> (u16, String, String) {
    let (status, body) = comprehend
        .call(operation, &json!({ "Filter": filter.clone() }))
        .await;
    (status, error_code(&body), error_message(&body))
}

/// Submit one sentiment job, returning its `JobId`.
async fn start_sentiment_job(comprehend: &Comprehend, job_name: &str) -> String {
    let output = comprehend
        .ok(
            "StartSentimentDetectionJob",
            &json!({
                "JobName": job_name,
                "LanguageCode": "en",
                "InputDataConfig": { "S3Uri": format!("s3://{BUCKET}/input/") },
                "OutputDataConfig": { "S3Uri": format!("s3://{BUCKET}/output/") },
                "DataAccessRoleArn": ROLE_ARN,
            }),
        )
        .await;
    output["JobId"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a JobId, got {output}"))
        .to_string()
}

/// The status `job_id` reports right now.
async fn job_status(comprehend: &Comprehend, job_id: &str) -> String {
    let output = comprehend
        .ok("DescribeSentimentDetectionJob", &json!({ "JobId": job_id }))
        .await;
    output["SentimentDetectionJobProperties"]["JobStatus"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a JobStatus, got {output}"))
        .to_string()
}

/// Poll `job_id` until it reports one of [`TERMINAL_STATUSES`], and report that
/// status.
async fn settled_status(comprehend: &Comprehend, job_id: &str) -> String {
    let started = Instant::now();
    loop {
        let status = job_status(comprehend, job_id).await;
        if TERMINAL_STATUSES.contains(&status.as_str()) {
            return status;
        }
        assert!(
            started.elapsed() < SETTLE_TIMEOUT,
            "case \"a settled job\": expected one of {TERMINAL_STATUSES:?} once the clock \
             owed the job its terminal status, got {status:?}"
        );
        sleep(POLL_INTERVAL);
    }
}

#[tokio::test]
async fn a_filter_setting_more_than_one_criterion_is_an_invalid_request() {
    let comprehend = Comprehend::new();

    for (family_index, operation) in LIST_OPERATIONS.iter().enumerate() {
        // Every combination of two or more of the four criteria, including the full
        // set: the rule counts the criteria, so each of them refuses.
        for selected in 0..(1usize << FILTER_MEMBERS.len()) {
            if selected.count_ones() < 2 {
                continue;
            }
            let filter = filter_of(selected, family_index + selected);
            let case = format!("{operation}/{}", names_of(selected));
            let (status, code, message) = refusal(&comprehend, operation, &filter).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400 for {filter}, got {status} with {code}: {message}"
            );
            assert_eq!(
                code, "InvalidRequestException",
                "case {case:?}: expected InvalidRequestException for {filter}, got {code}: \
                 {message}"
            );
            assert_eq!(
                message, MULTI_CRITERION_FILTER_MESSAGE,
                "case {case:?}: expected {MULTI_CRITERION_FILTER_MESSAGE:?} for {filter}, \
                 got {message:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_filter_setting_at_most_one_criterion_is_accepted() {
    let comprehend = Comprehend::new();

    for (family_index, operation) in LIST_OPERATIONS.iter().enumerate() {
        // No filter at all, and each single criterion on its own: the cardinality rule
        // refuses only over-specification.
        for selected in 0..(1usize << FILTER_MEMBERS.len()) {
            if selected.count_ones() > 1 {
                continue;
            }
            let filter = filter_of(selected, family_index + selected);
            let case = format!("{operation}/{}", names_of(selected));
            let (status, body) = comprehend
                .call(operation, &json!({ "Filter": filter.clone() }))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 for {filter}, got {status}: {body}"
            );
        }
    }
}

#[tokio::test]
async fn the_refusal_is_the_same_whatever_the_jobs_are_doing() {
    let comprehend = Comprehend::new();
    let job_name = "multi-criterion-state-independent";
    // The two criteria the recorded client combined, with the status the job itself
    // ends up reporting, so nothing about the refusal can depend on the filter
    // selecting no record.
    let filter = json!({ "JobName": job_name, "JobStatus": "COMPLETED" });

    let empty_store = refusal(&comprehend, "ListSentimentDetectionJobs", &filter).await;
    assert_eq!(
        empty_store,
        (
            400,
            "InvalidRequestException".to_string(),
            MULTI_CRITERION_FILTER_MESSAGE.to_string()
        ),
        "case \"an empty store\": expected the fixed refusal, got {empty_store:?}"
    );

    let job_id = start_sentiment_job(&comprehend, job_name).await;
    let in_flight = refusal(&comprehend, "ListSentimentDetectionJobs", &filter).await;
    assert_eq!(
        in_flight, empty_store,
        "case \"a job still running\": expected the same refusal as over an empty store \
         ({empty_store:?}), got {in_flight:?}"
    );

    // A single criterion still lists the job while the other half of the same filter
    // is refused.
    let listed = comprehend
        .ok(
            "ListSentimentDetectionJobs",
            &json!({ "Filter": { "JobName": job_name } }),
        )
        .await;
    let ids: Vec<&str> = listed["SentimentDetectionJobPropertiesList"]
        .as_array()
        .map(|page| {
            page.iter()
                .filter_map(|job| job["JobId"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        ids,
        vec![job_id.as_str()],
        "case \"one criterion of the refused pair\": expected the started job, got {listed}"
    );

    let settled = settled_status(&comprehend, &job_id).await;
    let after = refusal(&comprehend, "ListSentimentDetectionJobs", &filter).await;
    assert_eq!(
        after, empty_store,
        "case \"a job settled at {settled}\": expected the same refusal as over an empty \
         store ({empty_store:?}), got {after:?}"
    );
}
