// SPDX-License-Identifier: CC0-1.0

//! What a REFUSED `DescribeRecommendationExportJobs` request leaves behind: nothing.
//!
//! The rule under test, which the reader of the export jobs shares with every other operation
//! of this service that refuses a request: a request the service refuses is refused before it
//! touches any store, so it changes nothing a later caller can observe. The one change this
//! reader makes on the way to an ANSWER is the delivery the clock has already made due — the
//! export objects of a job the clock has completed are written to the destination the job
//! names, and a destination that will not take them fails the job — so a refused request must
//! leave that delivery exactly as owed as it was: the objects still on the job, no failure
//! recorded against it, and nothing in the destination bucket.
//!
//! Each case is one refusal class this reader decides — a malformed list, a filter value
//! outside the model's vocabulary, a page token no walk of this reader minted, an account that
//! is not opted in, and a job id this Region reports no job for — and each is checked the way a
//! client sees it: the destination is read back over Amazon S3's own `GetObject`, and the
//! delivery is then shown to be STILL OWED by the first read this reader answers performing it.
//! A case whose destination is taken away before the refusal is the same rule from the other
//! side: a refusal that had tried the delivery would have failed the job permanently, so the
//! job could not report `Complete` once the bucket is back.
//!
//! The job the cases read is recorded with a creation instant already past its lifecycle, so
//! nothing here waits for the clock or depends on how fast the host runs.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::export::PendingExport;
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::{
    export_destination_keys, now_secs, service_state, ExportJob, EXPORT_JOB_STEP,
    JOB_STATUS_COMPLETE, MAX_REQUESTED_IDENTIFIERS, RESOURCE_TYPE_EC2_INSTANCE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_bucket, emulator_with_engine, error_code, get_object, opt_in, ACCOUNT, REGION,
};

/// The destination bucket the job these cases read exports to.
const BUCKET: &str = "refused-read-exports";

/// The bytes the recorded job is holding for its destination: what the delivery the clock owes
/// writes, and therefore what the destination holds once — and only once — this reader has
/// answered a request.
const EXPORT_FILE: &str = "accountId,instanceArn,finding\n\
                           000000000000,arn:aws:ec2:us-east-1:000000000000:instance/i-0,Optimized\n";

/// See [`EXPORT_FILE`]: the metadata file written beside it.
const METADATA_FILE: &str = "{\"resourceType\":\"Ec2Instance\"}";

/// A job id nothing in this emulator minted, which is what a reader of this Region reports no
/// job for.
const UNKNOWN_JOB_ID: &str = "11111111-2222-4333-8444-555555555555";

/// Record one export job whose completion the clock has ALREADY made due, still holding the two
/// objects its destination is owed, and answer the record as stored.
///
/// A job's `JobStatus` is derived from its creation instant rather than stored, so a suite
/// reaches the end of the lifecycle by recording that instant in the past instead of waiting for
/// the clock to cross it. The record is placed in the store directly because what is under test
/// is what a REFUSED read does to a delivery already owed, and an export call would schedule a
/// delivery of its own.
fn record_due_job(engine: &Arc<engine::InMemoryEngine>) -> ExportJob {
    let state = service_state(&**engine).expect("the engine bears this service's state");
    let mut store = state.lock();
    let job_id = store.export_jobs.mint_job_id();
    let (key, metadata_key) = export_destination_keys(
        Some("quarterly"),
        ACCOUNT,
        RESOURCE_TYPE_EC2_INSTANCE,
        &job_id,
    );
    store.export_jobs.insert(ExportJob {
        job_id,
        sequence: 0,
        region: REGION.to_string(),
        resource_type: RESOURCE_TYPE_EC2_INSTANCE.to_string(),
        bucket: BUCKET.to_string(),
        key,
        metadata_key,
        // One whole lifecycle behind the clock: the completion, and so the delivery, is due.
        created_at: now_secs() - 4.0 * EXPORT_JOB_STEP.as_secs_f64(),
        pending: Some(PendingExport {
            export_file: EXPORT_FILE.to_string(),
            metadata_file: METADATA_FILE.to_string(),
        }),
        failure_reason: None,
    })
}

/// The bytes the destination holds under `key`, or `None` when it holds no such object — read
/// over Amazon S3's own `GetObject`, the way a client downloads an exported file.
async fn stored_object(router: &MultiServiceRouter, case: &str, key: &str) -> Option<Vec<u8>> {
    let (status, body) = get_object(router, BUCKET, key).await;
    match status {
        200 => Some(body),
        404 => None,
        other => panic!(
            "case {case:?}: reading {key} answered {other}: {}",
            String::from_utf8_lossy(&body)
        ),
    }
}

/// What the destination holds under one key, as an assertion message states it.
fn shown(stored: &Option<Vec<u8>>) -> String {
    stored.as_ref().map_or_else(
        || "nothing".to_string(),
        |bytes| String::from_utf8_lossy(bytes).into_owned(),
    )
}

/// The job `job_id` as a read this reader ANSWERS reports it.
async fn answered_job(router: &MultiServiceRouter, case: &str, job_id: &str) -> Value {
    let (status, body) = call(
        router,
        "DescribeRecommendationExportJobs",
        json!({ "jobIds": [job_id] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading job {job_id} must be answered, got {status}: {body}"
    );
    body["recommendationExportJobs"]
        .as_array()
        .and_then(|jobs| jobs.first())
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: no job reported for {job_id}, got {body}"))
}

/// A list of job ids one longer than the ceiling this service bounds an identifier list by.
fn too_many_job_ids() -> Vec<String> {
    (0..=MAX_REQUESTED_IDENTIFIERS)
        .map(|index| format!("11111111-2222-4333-8444-{index:012}"))
        .collect()
}

/// Every refusal class this reader decides leaves the delivery the clock owes exactly as owed:
/// the destination holds neither object after the refusal, and the first read the reader ANSWERS
/// still performs the delivery and reports the job `Complete` with no failure reason.
#[tokio::test]
async fn a_refused_read_of_the_export_jobs_writes_nothing() {
    // (case, the account is opted in, the destination exists, the request, its status, its code)
    let rows: Vec<(&str, bool, bool, Value, u16, &str)> = vec![
        (
            "a job id list past the ceiling",
            true,
            true,
            json!({ "jobIds": too_many_job_ids() }),
            400,
            "InvalidParameterValueException",
        ),
        (
            "an empty job id",
            true,
            true,
            json!({ "jobIds": [""] }),
            400,
            "InvalidParameterValueException",
        ),
        (
            "a filter value outside the model's vocabulary",
            true,
            true,
            json!({ "filters": [{ "name": "JobStatus", "values": ["NearlyComplete"] }] }),
            400,
            "InvalidParameterValueException",
        ),
        (
            "a page token no walk of this reader minted",
            true,
            true,
            json!({ "nextToken": "1" }),
            400,
            "InvalidParameterValueException",
        ),
        (
            "an account that is not opted in",
            false,
            true,
            json!({}),
            403,
            "OptInRequiredException",
        ),
        (
            "a job id this Region reports no job for",
            true,
            true,
            json!({ "jobIds": [UNKNOWN_JOB_ID] }),
            404,
            "ResourceNotFoundException",
        ),
        (
            "an account that is not opted in, with the destination taken away",
            false,
            false,
            json!({}),
            403,
            "OptInRequiredException",
        ),
        (
            "a job id this Region reports no job for, with the destination taken away",
            true,
            false,
            json!({ "jobIds": [UNKNOWN_JOB_ID] }),
            404,
            "ResourceNotFoundException",
        ),
    ];

    for (case, opted_in, destination_exists, request, status, code) in rows {
        // A fresh emulator per row, so each refusal is the only call that could have written.
        let (router, engine) = emulator_with_engine();
        if destination_exists {
            create_bucket(&router, BUCKET).await;
        }
        if opted_in {
            opt_in(&router).await;
        }
        let job = record_due_job(&engine);

        let (answered_status, body) =
            call(&router, "DescribeRecommendationExportJobs", request.clone()).await;
        assert_eq!(
            answered_status, status,
            "case {case:?}: expected {request} to be refused {status}, got {answered_status}: \
             {body}"
        );
        assert_eq!(
            error_code(&body),
            code,
            "case {case:?}: expected {code}, got {body}"
        );

        // The refused request delivered nothing to the destination.
        if destination_exists {
            for key in [job.key.as_str(), job.metadata_key.as_str()] {
                let stored = stored_object(&router, case, key).await;
                assert!(
                    stored.is_none(),
                    "case {case:?}: a refused read writes no object, got {key} holding {}",
                    shown(&stored)
                );
            }
        }

        // And the delivery is still OWED: the first read this reader ANSWERS performs it. A
        // refusal that had taken the objects off the job would leave nothing to deliver, and one
        // that had tried the delivery against a destination that was gone would have recorded a
        // failure the job could never shed.
        if !opted_in {
            opt_in(&router).await;
        }
        if !destination_exists {
            create_bucket(&router, BUCKET).await;
        }
        let reported = answered_job(&router, case, &job.job_id).await;
        assert_eq!(
            reported["status"].as_str(),
            Some(JOB_STATUS_COMPLETE),
            "case {case:?}: the job a refused read left alone completes, got {reported}"
        );
        assert_eq!(
            reported["failureReason"],
            Value::Null,
            "case {case:?}: a refused read records no failure against the job, got {reported}"
        );
        for (key, expected) in [
            (job.key.as_str(), EXPORT_FILE),
            (job.metadata_key.as_str(), METADATA_FILE),
        ] {
            let stored = stored_object(&router, case, key).await;
            assert_eq!(
                stored.as_deref(),
                Some(expected.as_bytes()),
                "case {case:?}: the answered read delivers {key}, got {}",
                shown(&stored)
            );
        }
    }
}
