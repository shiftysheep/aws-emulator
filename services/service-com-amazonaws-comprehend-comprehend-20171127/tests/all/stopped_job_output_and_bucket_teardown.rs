// SPDX-License-Identifier: CC0-1.0

//! What an asynchronous analysis job leaves behind in the bucket `OutputDataConfig`
//! names, and whether that bucket can then be torn down.
//!
//! RULE: an analysis job's output is the output of the processing the job carried out,
//! so a job a caller STOPS before that processing is over leaves nothing of its run in
//! its output location — `Stop*DetectionJob` writes "any documents already processed" to
//! the output location and nothing else, and the batch this emulator runs for a job is
//! processed as one unit over the job's own processing span — while a job left to finish
//! keeps the output file `OutputDataConfig$S3Uri` documents. Amazon S3's own teardown
//! rule then follows from what is really held: "all objects (including all object
//! versions and delete markers) in the bucket must be deleted before the bucket itself
//! can be deleted" (`DeleteBucket`), so a client that deletes the objects IT put in the
//! bucket and then deletes the bucket is answered 204 No Content when the only thing
//! that could still be held is the output of a job that never finished, and 409
//! `BucketNotEmpty` while an object really is still held.
//!
//! The first suite is a TABLE over every family whose `Start*DetectionJob` performs a
//! run AND whose jobs can be stopped: they differ along the artifact the run writes (one
//! compressed archive, or one plain-text file per input file), the analysis-type token
//! their output directory is named after, and the members their submission carries. The
//! second drives the same bucket through a job that is NOT stopped, over both artifact
//! shapes, so the first suite's emptiness is the stop's doing rather than a run that
//! writes nothing.

// `std::thread::sleep`, not `tokio::time::sleep`: the workspace's shared `tokio` carries
// no `time` feature, so there is no timer driver. It is safe here only because every call
// below is awaited sequentially on a current-thread runtime with nothing in the
// background.
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::comprehend_client::{create_bucket_payload, Comprehend, ACCOUNT_ID};

/// The bucket each row stages its input in and points its output at — the one bucket a
/// client created, filled, emptied and then deleted.
const BUCKET: &str = "job-output-teardown-bucket";

/// The prefix the input documents are staged under.
const INPUT_PREFIX: &str = "in/";

/// The prefix every submission names as its `OutputDataConfig$S3Uri`.
const OUTPUT_PREFIX: &str = "out/";

/// The input objects a row stages, as `(key, body)`. Two files, so a family whose
/// artifact is one file per input file writes more than one object.
const INPUT_OBJECTS: &[(&str, &str)] = &[
    (
        "in/first.txt",
        "The new laptop screen is broken. Send a replacement screen for the laptop.",
    ),
    (
        "in/second.txt",
        "Amy Jones in Seattle signed the annual support contract on Monday.",
    ),
];

/// The role ARN every submission names.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/ComprehendRole";

/// Longest a poll waits for the clock to owe a job its next status. A job walks two phase
/// spans (`crate::state::LIFECYCLE_PHASE_SPAN` each) to a terminal status; this leaves
/// ample head-room on a loaded machine.
const SETTLE_TIMEOUT: Duration = Duration::from_secs(60);

/// How often a poll loop looks again. Nothing is asserted about this interval: it is how
/// fast the store is asked, not a deadline.
const POLL_INTERVAL: Duration = Duration::from_millis(40);

/// The error code Amazon S3 refuses the delete of a bucket that still holds something
/// with, which `DeleteBucket` documents and the model carries no shape for.
const BUCKET_NOT_EMPTY: &str = "BucketNotEmpty";

/// One analysis-job family: the operations that start, stop and report its jobs, the
/// token its output directory is named after, and the members its submission carries
/// beyond the ones every family shares.
struct Family {
    case: &'static str,
    start: &'static str,
    stop: &'static str,
    describe: &'static str,
    properties: &'static str,
    /// The `<ANALYSIS_TYPE>` of the `<account-id>-<ANALYSIS_TYPE>-<JobId>` directory
    /// `OutputDataConfig$S3Uri` documents the service creating for each job.
    analysis_type: &'static str,
    extra: &'static [(&'static str, &'static str)],
}

/// Every family whose `Start*DetectionJob` performs a run and whose jobs the API can
/// stop. The classification family runs too but the model declares no stop for it, and
/// the events and topics families are not implemented, so neither can be driven here.
const FAMILIES: &[Family] = &[
    Family {
        case: "key phrases, whose artifact is one compressed archive",
        start: "StartKeyPhrasesDetectionJob",
        stop: "StopKeyPhrasesDetectionJob",
        describe: "DescribeKeyPhrasesDetectionJob",
        properties: "KeyPhrasesDetectionJobProperties",
        analysis_type: "KP",
        extra: &[("LanguageCode", "en")],
    },
    Family {
        case: "PII entities, whose artifact is one plain-text file per input file",
        start: "StartPiiEntitiesDetectionJob",
        stop: "StopPiiEntitiesDetectionJob",
        describe: "DescribePiiEntitiesDetectionJob",
        properties: "PiiEntitiesDetectionJobProperties",
        analysis_type: "PII",
        extra: &[("LanguageCode", "en"), ("Mode", "ONLY_OFFSETS")],
    },
    Family {
        case: "sentiment",
        start: "StartSentimentDetectionJob",
        stop: "StopSentimentDetectionJob",
        describe: "DescribeSentimentDetectionJob",
        properties: "SentimentDetectionJobProperties",
        analysis_type: "SENTIMENT",
        extra: &[("LanguageCode", "en")],
    },
    Family {
        case: "targeted sentiment",
        start: "StartTargetedSentimentDetectionJob",
        stop: "StopTargetedSentimentDetectionJob",
        describe: "DescribeTargetedSentimentDetectionJob",
        properties: "TargetedSentimentDetectionJobProperties",
        analysis_type: "TS",
        extra: &[("LanguageCode", "en")],
    },
    Family {
        case: "entities",
        start: "StartEntitiesDetectionJob",
        stop: "StopEntitiesDetectionJob",
        describe: "DescribeEntitiesDetectionJob",
        properties: "EntitiesDetectionJobProperties",
        analysis_type: "NER",
        extra: &[("LanguageCode", "en")],
    },
    Family {
        // The one family whose submission names no language: detecting it is the job.
        case: "dominant language, whose submission names no language",
        start: "StartDominantLanguageDetectionJob",
        stop: "StopDominantLanguageDetectionJob",
        describe: "DescribeDominantLanguageDetectionJob",
        properties: "DominantLanguageDetectionJobProperties",
        analysis_type: "LANGUAGE",
        extra: &[],
    },
];

/// A submission of `family` reading [`INPUT_PREFIX`] and writing under [`OUTPUT_PREFIX`].
fn submission(family: &Family) -> Value {
    let mut body = json!({
        "JobName": "output-teardown-job",
        "InputDataConfig": {
            "S3Uri": format!("s3://{BUCKET}/{INPUT_PREFIX}"),
            "InputFormat": "ONE_DOC_PER_FILE",
        },
        "OutputDataConfig": { "S3Uri": format!("s3://{BUCKET}/{OUTPUT_PREFIX}") },
        "DataAccessRoleArn": ROLE_ARN,
    });
    for (member, value) in family.extra {
        body[*member] = json!(value);
    }
    body
}

/// Create [`BUCKET`] and stage [`INPUT_OBJECTS`] in it, through the object store's own
/// writes, so a run reads only what that store really holds.
async fn seed(comprehend: &Comprehend, case: &str) {
    let (status, body) = comprehend
        .s3(
            "PUT",
            &format!("/{BUCKET}"),
            create_bucket_payload().as_bytes(),
        )
        .await;
    assert_eq!(
        status,
        200,
        "case {case:?}: CreateBucket must answer 200, got {status}: {:?}",
        String::from_utf8_lossy(&body)
    );
    for (key, document) in INPUT_OBJECTS {
        let (status, body) = comprehend
            .s3("PUT", &format!("/{BUCKET}/{key}"), document.as_bytes())
            .await;
        assert_eq!(
            status,
            200,
            "case {case:?}: PutObject {key:?} must answer 200, got {status}: {:?}",
            String::from_utf8_lossy(&body)
        );
    }
}

/// Every key `ListObjectsV2` reports under `prefix`, as a client looking for a job's
/// output reads them.
async fn listed_keys(comprehend: &Comprehend, case: &str, prefix: &str) -> Vec<String> {
    let (status, body) = comprehend
        .s3("GET", &format!("/{BUCKET}?list-type=2&prefix={prefix}"), b"")
        .await;
    let document = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: listing {prefix:?} must answer 200, got {status}: {document:?}"
    );
    document
        .split("<Key>")
        .skip(1)
        .filter_map(|rest| rest.split("</Key>").next())
        .map(str::to_string)
        .collect()
}

/// Delete one object, as the client that put it tears it down.
async fn delete_object(comprehend: &Comprehend, case: &str, key: &str) {
    let (status, body) = comprehend
        .s3("DELETE", &format!("/{BUCKET}/{key}"), b"")
        .await;
    assert_eq!(
        status,
        204,
        "case {case:?}: deleting {key:?} must answer 204, got {status}: {:?}",
        String::from_utf8_lossy(&body)
    );
}

/// `DELETE /{BUCKET}`: the HTTP status and the body the object store answered with.
async fn delete_bucket(comprehend: &Comprehend) -> (u16, String) {
    let (status, body) = comprehend.s3("DELETE", &format!("/{BUCKET}"), b"").await;
    (status, String::from_utf8_lossy(&body).to_string())
}

/// The properties `family`'s Describe reports for `job_id`.
async fn describe(comprehend: &Comprehend, family: &Family, job_id: &str) -> Value {
    let output = comprehend
        .ok(family.describe, &json!({ "JobId": job_id }))
        .await;
    output[family.properties].clone()
}

/// The directory `OutputDataConfig$S3Uri` documents the service creating for one job:
/// `<account-id>-<ANALYSIS_TYPE>-<JobId>/` under the submitted prefix.
fn job_directory(family: &Family, job_id: &str) -> String {
    format!(
        "{OUTPUT_PREFIX}{ACCOUNT_ID}-{}-{job_id}/",
        family.analysis_type
    )
}

/// Submit one job of `family` and answer the `JobId` it minted.
async fn start(comprehend: &Comprehend, family: &Family) -> String {
    let output = comprehend.ok(family.start, &submission(family)).await;
    output["JobId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: the submission answers a JobId, got {output}",
                family.case
            )
        })
        .to_string()
}

/// Look again until `job_id` reports `wanted`, answering the properties that reported it.
async fn poll_until_status(
    comprehend: &Comprehend,
    family: &Family,
    job_id: &str,
    wanted: &str,
) -> Value {
    let case = family.case;
    let started = Instant::now();
    let mut seen: Vec<String> = Vec::new();
    loop {
        let properties = describe(comprehend, family, job_id).await;
        let status = properties["JobStatus"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if seen.last() != Some(&status) {
            seen.push(status.clone());
        }
        if status == wanted {
            return properties;
        }
        assert!(
            started.elapsed() < SETTLE_TIMEOUT,
            "case {case:?}: the job never reported {wanted:?}; statuses seen: {seen:?}"
        );
        sleep(POLL_INTERVAL);
    }
}

#[tokio::test]
async fn a_stopped_jobs_run_leaves_nothing_in_the_output_bucket() {
    for family in FAMILIES {
        let case = family.case;
        let comprehend = Comprehend::with_object_storage();
        seed(&comprehend, case).await;

        let job_id = start(&comprehend, family).await;
        let (status, stopped) = comprehend
            .call(family.stop, &json!({ "JobId": &job_id }))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the stop must be accepted, got {status}: {stopped}"
        );
        assert_eq!(
            stopped["JobStatus"].as_str(),
            Some("STOP_REQUESTED"),
            "case {case:?}: a stop on a non-terminal job answers STOP_REQUESTED, got \
             {stopped}"
        );

        // The job still reports its own output location — the location is a property of
        // the job, not of its outcome — and that location is inside the job's own
        // directory, which is the one the assertion below is over.
        let directory = job_directory(family, &job_id);
        let properties = describe(&comprehend, family, &job_id).await;
        let reported = properties["OutputDataConfig"]["S3Uri"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            reported,
            format!("s3://{BUCKET}/{directory}output/{}", archive_or_nothing(family)),
            "case {case:?}: expected the job's own output location, got {properties}"
        );

        // Nothing of the run is held in that directory: the job's processing never
        // finished, so there is no output of it.
        let left = listed_keys(&comprehend, case, &directory).await;
        assert!(
            left.is_empty(),
            "case {case:?}: a stopped job leaves nothing in {directory:?}, found {left:?}"
        );

        // And the whole bucket holds exactly what the CLIENT put in it.
        let staged: Vec<String> = INPUT_OBJECTS
            .iter()
            .map(|(key, _)| (*key).to_string())
            .collect();
        let held = listed_keys(&comprehend, case, "").await;
        assert_eq!(
            held, staged,
            "case {case:?}: the bucket must hold the staged input and nothing else"
        );

        // So the documented teardown — delete the objects, then the bucket — completes.
        for (key, _) in INPUT_OBJECTS {
            delete_object(&comprehend, case, key).await;
        }
        let (status, body) = delete_bucket(&comprehend).await;
        assert_eq!(
            status, 204,
            "case {case:?}: DeleteBucket on an emptied bucket answers 204, got {status}: \
             {body:?}"
        );
        assert!(
            body.is_empty(),
            "case {case:?}: a 204 No Content carries no body, got {body:?}"
        );
    }
}

/// The file name the job's output location names inside its own `output/` directory: the
/// archive `OutputDataConfig$S3Uri` documents ("the location of the output file, called
/// `output.tar.gz`") for a family whose output is that archive, and nothing for the PII
/// family, whose output is one file per input file and whose location is therefore the
/// directory itself.
fn archive_or_nothing(family: &Family) -> &'static str {
    if family.analysis_type == "PII" {
        ""
    } else {
        "output.tar.gz"
    }
}

#[tokio::test]
async fn a_job_left_to_finish_keeps_the_output_its_run_wrote() {
    // Both artifact shapes: the one compressed archive, and the one plain-text file per
    // input file. Which family writes which is `JobFamily::output_is_archive`'s reading of
    // `OutputDataConfig$S3Uri`.
    for family in FAMILIES
        .iter()
        .filter(|family| matches!(family.analysis_type, "KP" | "PII"))
    {
        let case = family.case;
        let comprehend = Comprehend::with_object_storage();
        seed(&comprehend, case).await;

        let job_id = start(&comprehend, family).await;
        let properties = poll_until_status(&comprehend, family, &job_id, "COMPLETED").await;
        assert!(
            properties["Message"].is_null(),
            "case {case:?}: a completed run has nothing to report, got {properties}"
        );

        // What the run wrote, under the job's own directory: one archive, or one `.out`
        // file per input file ("the output file name is the same as the input file, with
        // `.out` appended at the end").
        let directory = job_directory(family, &job_id);
        let expected: Vec<String> = if family.analysis_type == "PII" {
            INPUT_OBJECTS
                .iter()
                .map(|(key, _)| {
                    let file = key.strip_prefix(INPUT_PREFIX).unwrap_or(key);
                    format!("{directory}output/{file}.out")
                })
                .collect()
        } else {
            vec![format!("{directory}output/output.tar.gz")]
        };
        let written = listed_keys(&comprehend, case, &directory).await;
        assert_eq!(
            written, expected,
            "case {case:?}: a finished run's output must be held in {directory:?}"
        );

        // While it is held the bucket is not empty, so the teardown's last step is
        // refused — the other half of the same rule.
        let (status, body) = delete_bucket(&comprehend).await;
        assert_eq!(
            status, 409,
            "case {case:?}: DeleteBucket on a bucket that still holds the output must be \
             refused with 409, got {status}: {body:?}"
        );
        assert!(
            body.contains(BUCKET_NOT_EMPTY),
            "case {case:?}: the refusal carries {BUCKET_NOT_EMPTY}, got {body:?}"
        );

        // Once everything the bucket holds is deleted — the staged input and the run's
        // own output — the bucket goes.
        for (key, _) in INPUT_OBJECTS {
            delete_object(&comprehend, case, key).await;
        }
        for key in &written {
            delete_object(&comprehend, case, key).await;
        }
        let (status, body) = delete_bucket(&comprehend).await;
        assert_eq!(
            status, 204,
            "case {case:?}: DeleteBucket on an emptied bucket answers 204, got {status}: \
             {body:?}"
        );
    }
}
