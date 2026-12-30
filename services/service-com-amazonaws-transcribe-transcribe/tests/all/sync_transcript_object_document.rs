// SPDX-License-Identifier: CC0-1.0

//! The DOCUMENT a synchronous transcription writes at the Amazon S3 location its request
//! named, fetched back through the object store itself — the whole documented hand-off of
//! that path: write the transcript to Amazon S3, then read it from Amazon S3.
//!
//! THE RULE THESE ROWS ASSERT: "If you include `OutputConfiguration`, Amazon Transcribe
//! writes the transcript to the Amazon S3 location you specify instead, and the response
//! contains only that location" (`smithy_query(query="operation",
//! operation="TranscribeAudio")`), and `SyncOutputConfiguration$OutputMediaFileUri` is "In
//! a response, this is the location where Amazon Transcribe wrote your transcript"
//! (`smithy_query(query="shape", shape="SyncOutputConfiguration")`). The transcript that
//! moved out of the answer is what the object HOLDS: the very response document the same
//! request is answered with when it names no output location — the top-level
//! `TranscriptResponse` member, its `Metadata` and the results each file is named for,
//! every member spelled as the model names it. So each row asks for the same transcription
//! twice, once answered in the response and once written to a key, and the stored object
//! must be that answer's own document.
//!
//! The media type is RECORDED BEHAVIOUR: the model binds no content type to this object's
//! payload, and a `GetObject` of a transcript key is answered `content-type:
//! application/octet-stream`, the generic binary media type (RFC 2046 §4.5.1) — so the
//! write declares that, and a later read of the object reports it rather than the object
//! store's own default for a write that declared nothing.
//!
//! The rows differ along what the rule generalises over: which container the audio is in,
//! the rate it was spoken at, how many words it says, whether the output location is a key
//! or a prefix, and whether redaction was asked for and in which of its two forms.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::media_object_resolution::{given_bucket, given_object, s3, s3_response};
use crate::sync_transcription_of_spoken_media::{emulator, spoken};
use crate::transcription_jobs::{dispatch, Reply};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The bucket the spoken audio is uploaded into.
const BUCKET: &str = "example-written-transcript-media";

/// The bucket the transcripts are written into.
const OUTPUT_BUCKET: &str = "example-written-transcript-output";

/// The language told to each transcription, as `SyncLanguage` spells one.
const LANGUAGE: &str = "en";

/// The media type a read of a written transcript must report, recorded behaviour for this
/// object class: the generic binary media type, whose value has no variable part.
const TRANSCRIPT_MEDIA_TYPE: &str = "application/octet-stream";

/// The prefix the redacted transcript's file name carries: "Amazon Transcribe writes the
/// redacted transcript to the same location and adds `redacted-` before the file name"
/// (`smithy_query(query="shape", shape="SyncOutputConfiguration")`).
const REDACTED_PREFIX: &str = "redacted-";

/// One row of the table.
struct Row {
    /// What this row varies, named in every assertion it fails.
    case: &'static str,
    /// The key the row's audio is uploaded under.
    key: &'static str,
    /// The `OutputFormat` the audio is spoken into.
    format: &'static str,
    /// The sample rate it is spoken at, as the speaking service spells one.
    rate: &'static str,
    /// The text handed to the speaking service.
    text: &'static str,
    /// The `OutputMediaFileUri` path the transcription is directed at — a key, or a prefix
    /// the service names a file under.
    destination: &'static str,
    /// The `RedactionOutput` the request asks for, or `None` for a request asking for no
    /// redaction at all.
    redaction: Option<&'static str>,
}

/// The rows.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a sentence with a figure in it, written to the key the request spelled",
            key: "spoken/order.mp3",
            format: "mp3",
            rate: "22050",
            text: "Please send 12 boxes to the north office today.",
            destination: "transcripts/order.json",
            redaction: None,
        },
        Row {
            case: "the same sentence at another rate, written under a prefix",
            key: "spoken/order-16k.mp3",
            format: "mp3",
            rate: "16000",
            text: "Please send 12 boxes to the north office today.",
            destination: "transcripts/",
            redaction: None,
        },
        Row {
            case: "one word, in the other container that keeps no samples",
            key: "spoken/one-word.opus",
            format: "ogg_opus",
            rate: "48000",
            text: "Today.",
            destination: "transcripts/one-word.json",
            redaction: None,
        },
        Row {
            case: "both readings, where redaction asks for both",
            key: "spoken/both.mp3",
            format: "mp3",
            rate: "22050",
            text: "Please send the report to the office today.",
            destination: "transcripts/both.json",
            redaction: Some("redacted_and_unredacted"),
        },
        Row {
            case: "the redacted reading alone",
            key: "spoken/only.mp3",
            format: "mp3",
            rate: "22050",
            text: "Please send the report to the office today.",
            destination: "transcripts/only.json",
            redaction: Some("redacted"),
        },
    ]
}

/// `TranscribeAudio` over the stored object `key`, with `members` beside the language and
/// the media.
async fn transcribe(emulator: &MultiServiceRouter, key: &str, members: Value) -> Reply {
    let mut request = json!({
        "Language": LANGUAGE,
        "Media": {"MediaFileUri": format!("s3://{BUCKET}/{key}")},
    });
    let Value::Object(members) = members else {
        panic!("a row's members are a JSON object, got {members:?}");
    };
    for (member, value) in members {
        request[member] = value;
    }
    dispatch(emulator, "TranscribeAudio", request, Some(REGION)).await
}

/// The file name a redacted transcript is written under, beside the unredacted one.
fn redacted_key(key: &str) -> String {
    match key.rsplit_once('/') {
        Some((folder, file)) => format!("{folder}/{REDACTED_PREFIX}{file}"),
        None => format!("{REDACTED_PREFIX}{key}"),
    }
}

/// The key a row's answer must report, or `None` for a row whose location names a PREFIX,
/// under which "Amazon Transcribe writes the transcript ... to a file named with the
/// request ID of your call and a `.json` extension" — a name no expectation can spell.
///
/// "If you requested `redacted_and_unredacted` output, this is the location of the
/// unredacted transcript", so a request that asked for the redacted reading ALONE is
/// answered with the redacted file's own name ([`redacted_key`]).
fn expected_key(row: &Row) -> Option<String> {
    if row.destination.ends_with('/') {
        return None;
    }
    match row.redaction {
        Some("redacted") => Some(redacted_key(row.destination)),
        _ => Some(row.destination.to_string()),
    }
}

/// RULE: the object at the location the answer reports IS the response document of that
/// very call — the transcript under the top-level `TranscriptResponse` member — and it is
/// served under the generic binary media type.
#[tokio::test]
async fn the_written_transcript_is_the_response_document_of_the_same_call() {
    let emulator = emulator();
    given_bucket(&emulator, OUTPUT_BUCKET).await;

    for row in rows() {
        let audio = spoken(&emulator, row.case, row.text, row.format, row.rate).await;
        given_object(&emulator, BUCKET, row.key, &audio).await;

        // The same transcription, asked for TWICE: once answered in the response, which is
        // the document the other one must write.
        let mut members = json!({});
        if let Some(output) = row.redaction {
            members["ContentRedaction"] =
                json!({"RedactionType": "PII", "RedactionOutput": output});
        }
        let answered = transcribe(&emulator, row.key, members.clone()).await;
        let answered = answered.ok(row.case)["TranscriptResponse"].clone();
        assert!(
            answered.is_object(),
            "case {:?}: a request naming no output location is answered with the \
             transcript, got {answered:?}",
            row.case
        );

        members["OutputConfiguration"] = json!({
            "OutputMediaFileUri": format!("s3://{OUTPUT_BUCKET}/{}", row.destination)
        });
        let written = transcribe(&emulator, row.key, members).await;
        let body = written.ok(row.case);
        assert!(
            body["TranscriptResponse"].is_null(),
            "case {:?}: a request that named an output location is answered with that \
             location alone, got {body:?}",
            row.case
        );
        let reported = body["OutputConfiguration"]["OutputMediaFileUri"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {:?}: expected a reported location in {body:?}", row.case)
            });
        let reported = reported
            .strip_prefix(&format!("s3://{OUTPUT_BUCKET}/"))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected a location in the bucket the request named, got \
                     {reported:?}",
                    row.case
                )
            })
            .to_string();
        // WHERE the transcript went: the key the request spelled, carrying the redacted
        // prefix where the redacted transcript is the only file written, or — for a
        // location naming a prefix — a `.json` file the service named under it.
        match expected_key(&row) {
            Some(expected) => assert_eq!(
                reported, expected,
                "case {:?}: expected the location {expected:?} to be reported, got \
                 {reported:?}",
                row.case
            ),
            None => assert!(
                reported.starts_with(row.destination) && reported.ends_with(".json"),
                "case {:?}: expected a .json location under {:?}, got {reported:?}",
                row.case,
                row.destination
            ),
        }

        // WHICH file holds WHICH reading: the reported location is the unredacted
        // transcript wherever one was written, with the redacted one beside it, and the
        // redacted transcript alone where that is all the request asked for.
        let files: Vec<(String, &str)> = match row.redaction {
            None => vec![(reported.clone(), "Results")],
            Some("redacted") => vec![(reported.clone(), "RedactedResults")],
            Some(_) => vec![
                (reported.clone(), "Results"),
                (redacted_key(&reported), "RedactedResults"),
            ],
        };

        for (key, member) in &files {
            let case = format!("{} ({member} at {key})", row.case);
            let (status, headers, served) =
                s3_response(&emulator, "GET", &format!("/{OUTPUT_BUCKET}/{key}"), &[]).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the written transcript must be served, got HTTP {status}"
            );
            assert_eq!(
                headers
                    .get("content-type")
                    .and_then(|value| value.to_str().ok()),
                Some(TRANSCRIPT_MEDIA_TYPE),
                "case {case:?}: expected the object to be served as \
                 {TRANSCRIPT_MEDIA_TYPE:?}, got {:?}",
                headers.get("content-type")
            );
            let document: Value = serde_json::from_slice(&served).unwrap_or_else(|error| {
                panic!(
                    "case {case:?}: the written transcript is JSON ({error}): {:?}",
                    String::from_utf8_lossy(&served)
                )
            });
            let mut expected = ::serde_json::Map::new();
            expected.insert("Metadata".to_string(), answered["Metadata"].clone());
            expected.insert((*member).to_string(), answered[*member].clone());
            assert_eq!(
                document,
                json!({"TranscriptResponse": Value::Object(expected)}),
                "case {case:?}: the written document is the response document of the same \
                 call, got {document:?} against the answer {answered:?}"
            );
            // And it really carries a transcription rather than an empty shell: the words
            // the audio said, one item per token, with the stretch of audio each spoken
            // word is spoken over.
            let results = &document["TranscriptResponse"][*member];
            let transcript = results["Transcript"].as_str().unwrap_or_default();
            assert!(
                !transcript.is_empty(),
                "case {case:?}: the written transcript carries the speech of the audio, \
                 got {results:?}"
            );
            let items = results["Items"].as_array().unwrap_or_else(|| {
                panic!("case {case:?}: the written document carries an items list, got {results:?}")
            });
            assert!(
                !items.is_empty(),
                "case {case:?}: one item per token of the transcript, got {results:?}"
            );
            assert!(
                items[0]["StartTime"].as_f64().is_some()
                    && items[0]["EndTime"].as_f64().is_some(),
                "case {case:?}: a spoken word carries the stretch of audio it is spoken \
                 over, got {:?}",
                items[0]
            );
        }

        // Nothing else was written: a request that asked for no redaction leaves no
        // redacted file beside the one it named.
        if let Some(key) = row.redaction.is_none().then(|| redacted_key(&reported)) {
            let (status, _) =
                s3(&emulator, "GET", &format!("/{OUTPUT_BUCKET}/{key}"), &[]).await;
            assert_eq!(
                status, 404,
                "case {:?}: a request asking for no redaction writes no redacted file at \
                 {key:?}, got HTTP {status}",
                row.case
            );
        }
    }
}

/// RULE, at the other end of the same write: audio carrying no speech is written as the
/// empty reading — both members of the result PRESENT, under the same envelope and the
/// same media type — rather than as an absent member or an invented transcript.
#[tokio::test]
async fn audio_that_says_nothing_is_written_as_the_empty_reading() {
    let emulator = emulator();
    given_bucket(&emulator, OUTPUT_BUCKET).await;
    // The framing of an MPEG stream nobody spoke into.
    let mut silent: Vec<u8> = vec![0xFF, 0xFB, 0x90, 0xC0];
    silent.resize(4_096, 0);
    given_object(&emulator, BUCKET, "spoken/silence.mp3", &silent).await;

    let case = "audio nobody spoke into";
    let written = transcribe(
        &emulator,
        "spoken/silence.mp3",
        json!({
            "OutputConfiguration": {
                "OutputMediaFileUri": format!("s3://{OUTPUT_BUCKET}/transcripts/silence.json")
            }
        }),
    )
    .await;
    written.ok(case);

    let (status, headers, served) = s3_response(
        &emulator,
        "GET",
        &format!("/{OUTPUT_BUCKET}/transcripts/silence.json"),
        &[],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the written transcript must be served, got HTTP {status}"
    );
    assert_eq!(
        headers
            .get("content-type")
            .and_then(|value| value.to_str().ok()),
        Some(TRANSCRIPT_MEDIA_TYPE),
        "case {case:?}: expected the object to be served as {TRANSCRIPT_MEDIA_TYPE:?}, \
         got {:?}",
        headers.get("content-type")
    );
    let document: Value = serde_json::from_slice(&served).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: the written transcript is JSON ({error}): {:?}",
            String::from_utf8_lossy(&served)
        )
    });
    assert_eq!(
        document["TranscriptResponse"]["Results"],
        json!({"Transcript": "", "Items": []}),
        "case {case:?}: a transcription that recovered nothing writes the empty reading \
         with both members present, got {document:?}"
    );
}
