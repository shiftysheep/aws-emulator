// SPDX-License-Identifier: CC0-1.0

//! A declared `MediaSampleRateHertz` judged against the rate the job's own media
//! declares, end to end over the wire and over audio this emulator's own Amazon S3
//! holds.
//!
//! THE RULE UNDER TEST: `MediaSampleRateHertz` is "The sample rate, in hertz, of the
//! audio track in your input media file" (`smithy_query(query="doc",
//! shape="TranscriptionJob", member="MediaSampleRateHertz")`, and the same sentence on
//! `MedicalTranscriptionJob`), so a request only ever DECLARES it while the service reads
//! the figure out of the media itself — and a declaration the media's own container
//! header contradicts ends the job in the service's own modelled `FAILED` state carrying
//! the `FailureReason` the model enumerates for that disagreement ("The sample rate
//! specified in `MediaSampleRateHertz` doesn't match the sample rate detected in your
//! input media file", `smithy_query(query="doc", shape="TranscriptionJob",
//! member="FailureReason")`), with the DECLARED rate still reported, no transcript
//! location, nothing written where that transcript would have gone, and the same
//! sentence on the job's summary row in the `FAILED` listing. A job whose declaration
//! the media agrees with completes and its transcript is there.
//!
//! The rows differ along what the rule generalises over: which rate the stored audio
//! declares and which rate the request declares (both published bounds of the member,
//! rates between them, and audio whose own rate is past the bounds), whether the two
//! agree, which container the rate is read out of (RIFF/WAVE and FLAC), whether the media
//! declares a rate at all, whether the request declares one at all, and which of the two
//! families whose start carries the member is driven (`StartTranscriptionJob` and
//! `StartMedicalTranscriptionJob`; `StartCallAnalyticsJob` and `StartMedicalScribeJob`
//! carry no such member, so a request of theirs can contradict nothing).
//!
//! The media is a real audio file whose header states its rate, written with the writers
//! the suites beside this one already use, and uploaded to the Amazon S3 mounted beside
//! transcribe on one shared engine — the upload a caller performs before a start names
//! the location.

use serde_json::{json, Value};

use crate::determined_media_properties::wave;
use crate::media_object_resolution::{given_bucket, given_object, s3, MEDIA_BYTES};
use crate::sync_transcription::flac;
use crate::transcription_jobs::Transcribe;

/// The bucket every audio file below is uploaded to, as the caller uploads it before
/// naming it.
const MEDIA_BUCKET: &str = "example-declared-rate-media";

/// The bucket every row below directs its transcript into (`OutputBucketName`), created
/// before any row names it.
const OUTPUT_BUCKET: &str = "example-declared-rate-output";

/// The `OutputKey` every row below sends its transcript under: a PREFIX, so the one
/// object a completed job writes is `<prefix><job name>.json` and a failed job's prefix
/// holds nothing at all.
const OUTPUT_PREFIX: &str = "transcripts/";

/// The `FailureReason` a job whose declared `MediaSampleRateHertz` the stored audio
/// contradicts reports — the whole sentence fixed, carrying no value of the request or of
/// the record.
const SAMPLE_RATE_MISMATCH: &str = "The specified sample rate does not match the detected sample rate.";

/// The lowest and the highest rate `MediaSampleRateHertz` publishes (`@range(min: 8000,
/// max: 48000)`, `smithy_query(query="shape", shape="MediaSampleRateHertz")`): what a
/// finished job can report at all, which is why audio faster than the ceiling leaves the
/// member absent even though the service read its rate.
const PUBLISHED_RATES: std::ops::RangeInclusive<u32> = 8_000..=48_000;

/// What the media of a row DECLARES about itself, and in which container.
#[derive(Debug, Clone, Copy)]
enum Audio {
    /// A RIFF/WAVE file whose `fmt ` chunk states this rate.
    Wave(u32),
    /// A FLAC stream whose `STREAMINFO` block states this rate.
    Flac(u32),
    /// An object that is no audio container at all, so it declares no rate for anything
    /// to be judged against.
    Opaque,
}

impl Audio {
    /// The bytes stored for this media.
    fn bytes(self) -> Vec<u8> {
        match self {
            Self::Wave(rate) => wave(rate),
            // A tenth of a second, as the wave writer beside it writes: what the rule is
            // about is the rate the header states, not how long the audio is.
            Self::Flac(rate) => flac(rate, 0.1),
            Self::Opaque => MEDIA_BYTES.to_vec(),
        }
    }

    /// The extension the stored object is named with, which is what the format of a
    /// stored object is read from.
    fn extension(self) -> &'static str {
        match self {
            Self::Wave(_) | Self::Opaque => "wav",
            Self::Flac(_) => "flac",
        }
    }

    /// The rate this media's own header declares, or `None` for media declaring none.
    fn declares(self) -> Option<u32> {
        match self {
            Self::Wave(rate) | Self::Flac(rate) => Some(rate),
            Self::Opaque => None,
        }
    }
}

/// One row: what the stored audio declares, what the request declares, and whether the
/// two disagree.
struct Row {
    /// What this row varies, named in every assertion it fails.
    case: &'static str,
    /// The media the start is pointed at.
    audio: Audio,
    /// The `MediaSampleRateHertz` the start declares, or `None` for a start declaring
    /// none.
    declared: Option<u32>,
    /// Whether the declaration contradicts the stored audio, so the job must end
    /// `FAILED`.
    contradicted: bool,
}

/// The `MediaSampleRateHertz` the finished job of `row` must report: the rate the request
/// declared, kept whether the job completed or failed, and otherwise the service's own
/// determination — which is absent for media declaring no rate and for audio whose rate
/// the member cannot carry ([`PUBLISHED_RATES`]).
fn expected_rate(row: &Row) -> Value {
    if let Some(declared) = row.declared {
        return json!(declared);
    }
    match row.audio.declares() {
        Some(rate) if PUBLISHED_RATES.contains(&rate) => json!(rate),
        _ => Value::Null,
    }
}

/// The job name and the media key of row `index` of the table `prefix` names.
fn names(prefix: &str, index: usize, row: &Row) -> (String, String) {
    (
        format!("{prefix}-{index}"),
        format!("{prefix}/{index}.{}", row.audio.extension()),
    )
}

/// The emulator these rows run on: transcribe beside this emulator's own Amazon S3, on
/// one shared engine, with the bucket every row directs its transcript into created — a
/// start naming an output bucket the store does not hold is refused for it.
async fn transcribe() -> Transcribe {
    let transcribe = Transcribe::with_object_store();
    given_bucket(&transcribe.router, OUTPUT_BUCKET).await;
    transcribe
}

/// Upload the media of every row and answer the job names they were started under.
async fn given_media(transcribe: &Transcribe, rows: &[Row], prefix: &str) -> Vec<(String, String)> {
    let mut staged = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let (name, key) = names(prefix, index, row);
        given_object(&transcribe.router, MEDIA_BUCKET, &key, &row.audio.bytes()).await;
        staged.push((name, key));
    }
    staged
}

/// What every row asserts of the job it started, whichever family started it:
/// the status, the `FailureReason`, the rate reported back, whether a transcript location
/// is reported at all and whether anything is stored where that transcript would go.
async fn assert_outcome(transcribe: &Transcribe, row: &Row, name: &str, job: &Value) {
    let expected_status = if row.contradicted {
        "FAILED"
    } else {
        "COMPLETED"
    };
    assert_eq!(
        job["TranscriptionJobStatus"],
        json!(expected_status),
        "case {:?}: expected TranscriptionJobStatus {expected_status:?}, got {:?}",
        row.case,
        job["TranscriptionJobStatus"]
    );
    let expected_reason = if row.contradicted {
        json!(SAMPLE_RATE_MISMATCH)
    } else {
        Value::Null
    };
    assert_eq!(
        job["FailureReason"], expected_reason,
        "case {:?}: expected FailureReason {expected_reason:?}, got {:?}",
        row.case, job["FailureReason"]
    );
    let expected_rate = expected_rate(row);
    assert_eq!(
        job["MediaSampleRateHertz"], expected_rate,
        "case {:?}: expected MediaSampleRateHertz {expected_rate:?}, got {:?}",
        row.case, job["MediaSampleRateHertz"]
    );
    let reported = job["Transcript"]["TranscriptFileUri"].clone();
    assert_eq!(
        reported.is_null(),
        row.contradicted,
        "case {:?}: a failed job reports no transcript location and a completed one does, \
         got {reported:?}",
        row.case
    );
    // What is STORED where the transcript would be: a failed job produced no document, so
    // the object store holds nothing under the prefix the start named.
    let (status, body) = s3(
        &transcribe.router,
        "GET",
        &format!("/{OUTPUT_BUCKET}/{OUTPUT_PREFIX}{name}.json"),
        &[],
    )
    .await;
    let expected_http = if row.contradicted { 404 } else { 200 };
    assert_eq!(
        status,
        expected_http,
        "case {:?}: expected HTTP {expected_http} fetching {OUTPUT_PREFIX}{name}.json, got \
         {status} with body {:?}",
        row.case,
        String::from_utf8_lossy(&body)
    );
}

/// What the `FAILED` listing of a family says about one row's job: exactly one summary
/// for a job that failed and none for a job that completed, carrying the same sentence
/// the job itself reports.
async fn assert_failed_listing(
    transcribe: &Transcribe,
    row: &Row,
    name: &str,
    list: &str,
    summaries_member: &str,
) {
    let listed = transcribe
        .call(
            list,
            json!({"Status": "FAILED", "JobNameContains": name, "MaxResults": 100}),
        )
        .await;
    let summaries = listed.ok(row.case)[summaries_member].clone();
    let rows = summaries.as_array().cloned().unwrap_or_default();
    let expected_rows = usize::from(row.contradicted);
    assert_eq!(
        rows.len(),
        expected_rows,
        "case {:?}: expected {expected_rows} row(s) in the FAILED listing of {name:?}, got \
         {summaries:?}",
        row.case
    );
    for summary in &rows {
        assert_eq!(
            summary["FailureReason"],
            json!(SAMPLE_RATE_MISMATCH),
            "case {:?}: the summary must carry the same FailureReason, got {:?}",
            row.case,
            summary["FailureReason"]
        );
    }
}

/// The table both families are driven over, with the rates each family's own start may
/// declare substituted in: `MediaSampleRateHertz` is modelled `@range(min: 8000, max:
/// 48000)` on `StartTranscriptionJob` and `@range(min: 16000, max: 48000)` on
/// `StartMedicalTranscriptionJob` (`MedicalMediaSampleRateHertz`), so `low` is the lowest
/// rate the family's own member admits and the rows read it from the caller.
fn rows(low: u32) -> Vec<Row> {
    vec![
        Row {
            case: "a declared rate the wave header contradicts",
            audio: Audio::Wave(16_000),
            declared: Some(32_000),
            contradicted: true,
        },
        Row {
            case: "the declared rate the wave header states",
            audio: Audio::Wave(16_000),
            declared: Some(16_000),
            contradicted: false,
        },
        Row {
            case: "the lowest rate the start admits, declared over faster audio",
            audio: Audio::Wave(48_000),
            declared: Some(low),
            contradicted: true,
        },
        Row {
            case: "the highest rate the member publishes, declared over slower audio",
            audio: Audio::Wave(low),
            declared: Some(48_000),
            contradicted: true,
        },
        Row {
            case: "the highest rate the member publishes, which the audio states",
            audio: Audio::Wave(48_000),
            declared: Some(48_000),
            contradicted: false,
        },
        Row {
            case: "the lowest rate the start admits, which the audio states",
            audio: Audio::Wave(low),
            declared: Some(low),
            contradicted: false,
        },
        Row {
            case: "a declared rate a FLAC header contradicts",
            audio: Audio::Flac(44_100),
            declared: Some(24_000),
            contradicted: true,
        },
        Row {
            case: "a rate between the bounds, which a FLAC header states",
            audio: Audio::Flac(44_100),
            declared: Some(44_100),
            contradicted: false,
        },
        Row {
            case: "audio faster than the member publishes contradicts any declaration",
            audio: Audio::Flac(96_000),
            declared: Some(48_000),
            contradicted: true,
        },
        Row {
            case: "media declaring no rate contradicts nothing",
            audio: Audio::Opaque,
            declared: Some(16_000),
            contradicted: false,
        },
        Row {
            case: "a request declaring no rate contradicts nothing",
            audio: Audio::Wave(44_100),
            declared: None,
            contradicted: false,
        },
        Row {
            case: "neither the request nor the media declares a rate",
            audio: Audio::Opaque,
            declared: None,
            contradicted: false,
        },
    ]
}

#[tokio::test]
async fn a_transcription_job_fails_when_its_declared_rate_contradicts_its_media() {
    let transcribe = transcribe().await;
    // The lowest rate `MediaSampleRateHertz` admits on this start (`@range(min: 8000)`).
    let rows = rows(8_000);
    let staged = given_media(&transcribe, &rows, "declared-rate").await;

    for (row, (name, key)) in rows.iter().zip(&staged) {
        let mut request = json!({
            "TranscriptionJobName": name,
            "LanguageCode": "en-US",
            "Media": {"MediaFileUri": format!("s3://{MEDIA_BUCKET}/{key}")},
            "OutputBucketName": OUTPUT_BUCKET,
            "OutputKey": OUTPUT_PREFIX,
        });
        if let Some(declared) = row.declared {
            request["MediaSampleRateHertz"] = json!(declared);
        }
        transcribe
            .call("StartTranscriptionJob", request)
            .await
            .ok(row.case);
    }

    for (row, (name, _)) in rows.iter().zip(&staged) {
        let job = transcribe.transcription_job_settled(name, None).await;
        assert_outcome(&transcribe, row, name, &job).await;
        assert_failed_listing(
            &transcribe,
            row,
            name,
            "ListTranscriptionJobs",
            "TranscriptionJobSummaries",
        )
        .await;
    }
}

#[tokio::test]
async fn a_medical_transcription_job_fails_when_its_declared_rate_contradicts_its_media() {
    let transcribe = transcribe().await;
    // The lowest rate `MedicalMediaSampleRateHertz` admits (`@range(min: 16000)`), which
    // the request validator refuses anything below.
    let rows = rows(16_000);
    let staged = given_media(&transcribe, &rows, "medical-declared-rate").await;

    for (row, (name, key)) in rows.iter().zip(&staged) {
        let mut request = json!({
            "MedicalTranscriptionJobName": name,
            "LanguageCode": "en-US",
            "Media": {"MediaFileUri": format!("s3://{MEDIA_BUCKET}/{key}")},
            "OutputBucketName": OUTPUT_BUCKET,
            "OutputKey": OUTPUT_PREFIX,
            "Specialty": "PRIMARYCARE",
            "Type": "DICTATION",
        });
        if let Some(declared) = row.declared {
            request["MediaSampleRateHertz"] = json!(declared);
        }
        transcribe
            .call("StartMedicalTranscriptionJob", request)
            .await
            .ok(row.case);
    }

    for (row, (name, _)) in rows.iter().zip(&staged) {
        let job = transcribe.medical_transcription_job_settled(name, None).await;
        assert_outcome(&transcribe, row, name, &job).await;
        assert_failed_listing(
            &transcribe,
            row,
            name,
            "ListMedicalTranscriptionJobs",
            "MedicalTranscriptionJobSummaries",
        )
        .await;
    }
}
