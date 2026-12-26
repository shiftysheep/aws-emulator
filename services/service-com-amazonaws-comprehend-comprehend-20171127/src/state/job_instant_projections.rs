// SPDX-License-Identifier: CC0-1.0

//! The resolution every projection of a persisted analysis job reports its instants at.
//!
//! [`super::reported_instant`] decides the resolution ONCE; this module pins that every
//! `*JobProperties` shape an analysis-job record is projected into actually goes through
//! it, for every family and for both of a family's projections (its `Describe*` and its
//! `List*` report the same projection method). A projection that read the stored
//! `SystemTime` directly would report the host clock's own microsecond or nanosecond
//! tick, which is a timestamp shape no response of this service has.
//!
//! The instants a record holds are chosen here rather than read off the host clock, so
//! what a projection reports is compared against a known instant; the serialized wire
//! form the operations answer with is pinned end-to-end by the crate's integration suite.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ::aws_smithy_types::DateTime;

use super::*;

/// The two instants every analysis-job properties shape carries, as a projection reports
/// them: `SubmitTime` and `EndTime`.
type ProjectedInstants = (Option<DateTime>, Option<DateTime>);

/// One projection of a job record: the modelled shape it produces, named, and the
/// function that reads that shape's two instants.
type JobProjection = (&'static str, fn(&AnalysisJob) -> ProjectedInstants);

/// Every projection of an [`AnalysisJob`], named by the modelled shape it produces: one
/// entry per `*JobProperties` shape the service reports a job record as — the three the
/// shared projection macro writes plus the four hand-written ones.
const PROJECTIONS: &[JobProjection] = &[
    ("SentimentDetectionJobProperties", |job| {
        let projected = job.sentiment_detection_job_properties();
        (projected.submit_time, projected.end_time)
    }),
    ("KeyPhrasesDetectionJobProperties", |job| {
        let projected = job.key_phrases_detection_job_properties();
        (projected.submit_time, projected.end_time)
    }),
    ("TargetedSentimentDetectionJobProperties", |job| {
        let projected = job.targeted_sentiment_detection_job_properties();
        (projected.submit_time, projected.end_time)
    }),
    ("PiiEntitiesDetectionJobProperties", |job| {
        let projected = job.pii_entities_detection_job_properties();
        (projected.submit_time, projected.end_time)
    }),
    ("DominantLanguageDetectionJobProperties", |job| {
        let projected = job.dominant_language_detection_job_properties();
        (projected.submit_time, projected.end_time)
    }),
    ("EntitiesDetectionJobProperties", |job| {
        let projected = job.entities_detection_job_properties();
        (projected.submit_time, projected.end_time)
    }),
    ("DocumentClassificationJobProperties", |job| {
        let projected = job.document_classification_job_properties();
        (projected.submit_time, projected.end_time)
    }),
];

/// A job record holding exactly the instants a case chose; every other member is a value
/// a submission would have supplied and none of them is read by a projection's timestamps.
fn job_recorded_at(submit_time: SystemTime, end_time: Option<SystemTime>) -> AnalysisJob {
    AnalysisJob {
        seq: 1,
        job_id: "0123456789abcdef0123456789abcdef".to_string(),
        job_arn: "arn:aws:comprehend:us-east-1:123456789012:pii-entities-detection-job/1"
            .to_string(),
        job_name: Some("instant-projection".to_string()),
        job_status: "COMPLETED".to_string(),
        message: None,
        submit_time,
        end_time,
        in_progress_due_at: submit_time,
        terminal_due_at: submit_time,
        stopped_due_at: None,
        terminal_outcome: None,
        input_data_config: InputDataConfig {
            s3_uri: "s3://instant-projection/input/".to_string(),
            ..InputDataConfig::default()
        },
        output_data_config: OutputDataConfig {
            s3_uri: "s3://instant-projection/output/".to_string(),
            ..OutputDataConfig::default()
        },
        language_code: Some("en".to_string()),
        data_access_role_arn: "arn:aws:iam::123456789012:role/ComprehendRole".to_string(),
        volume_kms_key_id: None,
        vpc_config: None,
        tags: Vec::new(),
        client_request_token: None,
        mode: Some("ONLY_OFFSETS".to_string()),
        redaction_config: None,
        entity_recognizer_arn: None,
        flywheel_arn: None,
        document_classifier_arn: None,
        request_digest: "instant-projection".to_string(),
    }
}

/// `at` as whole epoch milliseconds, computed from the case's own offset rather than from
/// the code under test.
fn expected_millis(since_epoch: Duration) -> i64 {
    i64::try_from(since_epoch.as_millis()).expect("the instant fits in epoch milliseconds")
}

/// Assert that `reported` is the epoch-millisecond reading of `since_epoch` and carries no
/// finer tick than a millisecond.
fn assert_whole_milliseconds(case: &str, member: &str, reported: DateTime, since_epoch: Duration) {
    let reported_millis = reported.to_millis().unwrap_or_else(|_| {
        panic!("case {case:?}: expected {member} as epoch milliseconds, got {reported:?}")
    });
    assert_eq!(
        reported_millis,
        expected_millis(since_epoch),
        "case {case:?}: expected {member} to report {} epoch milliseconds, got {reported_millis}",
        expected_millis(since_epoch)
    );
    assert_eq!(
        reported.subsec_nanos() % 1_000_000,
        0,
        "case {case:?}: expected {member} to carry no sub-millisecond part, got {reported:?}"
    );
}

/// RULE: every projection of a job record reports `SubmitTime` and `EndTime` as the
/// stored instant's own WHOLE MILLISECONDS, whatever finer tick the clock the instant was
/// read from offers — the resolution is the service's, not the family's or the caller's.
#[test]
fn every_job_projection_reports_its_instants_at_millisecond_resolution() {
    // The rows differ along what the rule generalises over: where below a second each
    // stored instant sits, how fine the tick it carries is, and how far apart the two
    // instants of one record are.
    let rows = [
        (
            "both instants on a whole second",
            Duration::from_secs(1_700_000_000),
            Duration::from_secs(5),
        ),
        (
            "both instants on a whole millisecond",
            Duration::from_millis(1_700_000_000_250),
            Duration::from_millis(1_500),
        ),
        (
            "a microsecond past a millisecond",
            Duration::from_micros(1_700_000_000_250_001),
            Duration::from_micros(1_234_567),
        ),
        (
            "a nanosecond past a millisecond",
            Duration::from_nanos(1_700_000_000_250_000_001),
            Duration::from_nanos(1_234_567_891),
        ),
        (
            "the finest tick below the next second",
            Duration::from_nanos(1_700_000_000_999_999_999),
            Duration::from_nanos(999_999_999),
        ),
        ("the epoch itself", Duration::ZERO, Duration::from_nanos(1)),
    ];

    for (case, submitted_since_epoch, ran_for) in rows {
        let submit_time = UNIX_EPOCH + submitted_since_epoch;
        let ended_since_epoch = submitted_since_epoch + ran_for;
        let job = job_recorded_at(submit_time, Some(submit_time + ran_for));

        for (shape, project) in PROJECTIONS {
            let case = format!("{shape}/{case}");
            let (submit_reported, end_reported) = project(&job);
            let submit_reported = submit_reported
                .unwrap_or_else(|| panic!("case {case:?}: expected a SubmitTime, got none"));
            let end_reported = end_reported
                .unwrap_or_else(|| panic!("case {case:?}: expected an EndTime, got none"));
            assert_whole_milliseconds(&case, "SubmitTime", submit_reported, submitted_since_epoch);
            assert_whole_milliseconds(&case, "EndTime", end_reported, ended_since_epoch);
        }
    }
}

/// RULE: a projection reports the instants the RECORD holds and invents none — a job that
/// has not ended reports no `EndTime`, at every resolution its `SubmitTime` carries.
#[test]
fn a_job_that_has_not_ended_projects_no_end_time() {
    let rows = [
        ("on a whole second", Duration::from_secs(1_700_000_000)),
        (
            "a nanosecond past a millisecond",
            Duration::from_nanos(1_700_000_000_250_000_001),
        ),
    ];

    for (case, submitted_since_epoch) in rows {
        let job = job_recorded_at(UNIX_EPOCH + submitted_since_epoch, None);
        for (shape, project) in PROJECTIONS {
            let case = format!("{shape}/{case}");
            let (submit_reported, end_reported) = project(&job);
            let submit_reported = submit_reported
                .unwrap_or_else(|| panic!("case {case:?}: expected a SubmitTime, got none"));
            assert_whole_milliseconds(&case, "SubmitTime", submit_reported, submitted_since_epoch);
            assert!(
                end_reported.is_none(),
                "case {case:?}: expected no EndTime for a job that has not ended, got \
                 {end_reported:?}"
            );
        }
    }
}
