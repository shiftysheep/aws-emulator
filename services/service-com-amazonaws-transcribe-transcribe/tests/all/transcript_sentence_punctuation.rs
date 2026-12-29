// SPDX-License-Identifier: CC0-1.0

//! The PUNCTUATION a finished job's transcript document carries, end to end over the wire:
//! the media is uploaded into this emulator's own Amazon S3, a job is started over it, the
//! reader is polled until the job is finished and the document is fetched from the location
//! that reader reported.
//!
//! THE RULE THESE ROWS ASSERT: a transcript is WRITTEN text, so a stretch of speech is
//! written as the sentence it is. An item of the document is a word or a punctuation mark —
//! `SyncItem` is "A word or punctuation mark" in the model of the same service's
//! synchronous result (`smithy_query(query="doc", shape="SyncItem")`) and the batch
//! document's `items` are the same tokens — so the mark that closes an utterance is an item
//! of its own, carrying no `start_time` and no `end_time` because no stretch of audio is
//! spoken for a punctuation mark, and `results.transcripts[0].transcript` and the segment's
//! own `transcript` read that utterance with the mark attached to the last word.
//!
//! The rows differ along what the rule generalises over: how many utterances the recording
//! was spliced from (one, three), how many words each carries (one, several), and media
//! carrying no speech at all, which is no sentence and closes with nothing. The layers a
//! request may ask for over that word stream are rows of their own: the speaker a mark
//! belongs to, and the captions written from the same speech.
//!
//! The media is written the way the speaking service writes its `pcm` stream
//! (`service_common::spoken_audio`), through the fixture writer of
//! `crate::transcribed_speech`, and the emulator, the staged objects and the poll are that
//! suite's harness rather than a second one.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_output_objects::{finished_job, object_path, Family, Row, OUTPUT_BUCKET};
use crate::media_object_resolution::{call, emulator, given_bucket, given_object, s3, BUCKET};
use crate::transcribed_speech::{declared_media_bytes, FixtureUtterance, SAMPLE_RATE};

/// The mark a transcript closes a sentence with, as the served document spells it.
const MARK: &str = ".";

/// The `type` a document gives an item standing for a spoken word, and the one it gives a
/// punctuation mark.
const PRONUNCIATION: &str = "pronunciation";
const PUNCTUATION: &str = "punctuation";

/// One row: the utterances the recording is spliced from and the text the document must
/// report for the whole recording.
struct Case {
    /// What this row varies, named in every assertion it fails.
    case: &'static str,
    /// The job name and the key the row's media is staged under.
    name: &'static str,
    /// The utterances the recording is spliced from, each a list of words.
    utterances: &'static [&'static [&'static str]],
    /// The text the document must report — spelled out rather than computed the way the
    /// code is.
    reading: &'static str,
}

/// The rows.
fn rows() -> Vec<Case> {
    vec![
        Case {
            case: "one utterance of several words",
            name: "sentence-one-utterance",
            utterances: &[&["the", "kite", "drifted", "above", "the", "harbor"]],
            reading: "the kite drifted above the harbor.",
        },
        Case {
            case: "a recording spliced from three utterances",
            name: "sentence-three-utterances",
            utterances: &[
                &["the", "kite", "drifted"],
                &["the", "evening", "was", "quiet"],
                &["an", "orange", "sail", "crossed", "the", "bay"],
            ],
            reading: "the kite drifted. the evening was quiet. an orange sail crossed the bay.",
        },
        Case {
            case: "one utterance of a single word",
            name: "sentence-one-word",
            utterances: &[&["metformin"]],
            reading: "metformin.",
        },
        Case {
            case: "a recording nothing spoke into",
            name: "sentence-no-speech",
            utterances: &[&[]],
            reading: "",
        },
    ]
}

/// Start a transcription job over the media of `utterances`, poll it to COMPLETED and
/// answer the transcript document its reported location serves.
async fn served_transcript(
    router: &MultiServiceRouter,
    case: &str,
    name: &'static str,
    utterances: &[FixtureUtterance<'_>],
    members: Value,
) -> Value {
    let key = format!("sentences/{name}.wav");
    given_object(
        router,
        BUCKET,
        &key,
        &declared_media_bytes(case, utterances),
    )
    .await;
    let mut request = json!({
        "TranscriptionJobName": name,
        "LanguageCode": "en-US",
        "Media": {"MediaFileUri": format!("s3://{BUCKET}/{key}")},
        "MediaSampleRateHertz": SAMPLE_RATE,
        "MediaFormat": "wav",
        "OutputBucketName": OUTPUT_BUCKET,
        "OutputKey": format!("transcripts/{name}.json"),
    });
    for (member, value) in members.as_object().expect("the row's members are an object") {
        request[member] = value.clone();
    }
    call(router, "StartTranscriptionJob", request).await.ok(case);
    let job = finished_job(
        router,
        &Row {
            case: "a finished transcription job",
            family: Family::Transcription,
            name,
            output: || json!({}),
            buckets: &[],
            locations: 1,
        },
    )
    .await;
    let uri = job["Transcript"]["TranscriptFileUri"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a finished job reports its transcript"))
        .to_string();
    let path = object_path(case, &uri);
    let (status, body) = s3(router, "GET", &path, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the reported location {path} must serve the transcript, got HTTP \
         {status} with body {:?}",
        String::from_utf8_lossy(&body)
    );
    serde_json::from_slice(&body).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: the transcript at {path} is JSON: {error}, got {:?}",
            String::from_utf8_lossy(&body)
        )
    })
}

/// The items of `document` whose `type` is `kind`.
fn items_of<'a>(case: &str, document: &'a Value, kind: &str) -> Vec<&'a Value> {
    document["results"]["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a transcript carries an items list, got {document}"))
        .iter()
        .filter(|item| item["type"].as_str() == Some(kind))
        .collect()
}

/// The speech of every utterance, read as the sentence it is, is what the document reports,
/// and the mark that closes each sentence is an item of its own carrying no times.
#[tokio::test]
async fn a_transcript_closes_every_utterance_with_a_punctuation_item() {
    let router = emulator();
    given_bucket(&router, BUCKET).await;
    given_bucket(&router, OUTPUT_BUCKET).await;

    for row in &rows() {
        let fixture: Vec<FixtureUtterance<'_>> = row
            .utterances
            .iter()
            .map(|words| FixtureUtterance {
                language: Some("en-US"),
                voice: Some("Joanna"),
                words,
            })
            .collect();
        let document =
            served_transcript(&router, row.case, row.name, &fixture, json!({})).await;
        let results = &document["results"];
        assert_eq!(
            results["transcripts"][0]["transcript"].as_str(),
            Some(row.reading),
            "case {:?}: expected the speech read as sentences, got {results}",
            row.case
        );

        // One mark per utterance that carried words, and nothing closing a recording that
        // carried none.
        let sentences = row
            .utterances
            .iter()
            .filter(|words| !words.is_empty())
            .count();
        let words: usize = row.utterances.iter().map(|words| words.len()).sum();
        let spoken = items_of(row.case, &document, PRONUNCIATION);
        let marks = items_of(row.case, &document, PUNCTUATION);
        assert_eq!(
            (spoken.len(), marks.len()),
            (words, sentences),
            "case {:?}: expected one item per word and one mark per sentence, got {}",
            row.case,
            results["items"]
        );
        for (index, mark) in marks.iter().enumerate() {
            assert_eq!(
                (
                    mark["alternatives"][0]["content"].as_str(),
                    mark.get("start_time"),
                    mark.get("end_time"),
                ),
                (Some(MARK), None, None),
                "case {:?}: mark {index} closes a sentence and is spoken over no audio, \
                 got {mark}",
                row.case
            );
            assert!(
                mark["alternatives"][0]["confidence"].is_string(),
                "case {:?}: mark {index} is reported with a confidence, got {mark}",
                row.case
            );
        }

        // Every item belongs to the segment of the utterance it was read from, the closing
        // mark included, and the segment reads as that sentence.
        let segments = results["audio_segments"].as_array().unwrap_or_else(|| {
            panic!("case {:?}: results carries an audio_segments list, got {results}", row.case)
        });
        let mut reported: Vec<String> = Vec::new();
        for (index, segment) in segments.iter().enumerate() {
            let ids: Vec<u64> = segment["items"]
                .as_array()
                .unwrap_or_else(|| {
                    panic!("case {:?}: a segment lists its items, got {segment}", row.case)
                })
                .iter()
                .filter_map(Value::as_u64)
                .collect();
            let last = ids.last().copied().unwrap_or_default() as usize;
            let items = results["items"]
                .as_array()
                .expect("an items list");
            assert_eq!(
                items[last]["type"].as_str(),
                Some(PUNCTUATION),
                "case {:?}: segment {index} ends with the mark that closes it, got {segment}",
                row.case
            );
            reported.push(
                segment["transcript"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {:?}: a segment reads its own speech, got {segment}", row.case)
                    })
                    .to_string(),
            );
        }
        assert_eq!(
            reported.join(" "),
            row.reading,
            "case {:?}: the segments read as the whole transcript does, got {reported:?}",
            row.case
        );
    }
}

/// The mark that closes an utterance belongs to the SPEAKER who spoke it, so a partitioned
/// transcript labels it as it labels the words.
#[tokio::test]
async fn the_mark_closing_an_utterance_names_the_speaker_who_spoke_it() {
    let router = emulator();
    given_bucket(&router, BUCKET).await;
    given_bucket(&router, OUTPUT_BUCKET).await;

    let case = "two voices, one utterance each";
    let fixture = [
        FixtureUtterance {
            language: Some("en-US"),
            voice: Some("Joanna"),
            words: &["the", "kite", "drifted"],
        },
        FixtureUtterance {
            language: Some("en-US"),
            voice: Some("Matthew"),
            words: &["the", "evening", "was", "quiet"],
        },
    ];
    let document = served_transcript(
        &router,
        case,
        "sentence-two-speakers",
        &fixture,
        json!({"Settings": {"ShowSpeakerLabels": true, "MaxSpeakerLabels": 2}}),
    )
    .await;

    let marks = items_of(case, &document, PUNCTUATION);
    assert_eq!(
        marks.len(),
        fixture.len(),
        "case {case:?}: one mark per utterance, got {}",
        document["results"]["items"]
    );
    let speakers: Vec<&str> = marks
        .iter()
        .map(|mark| {
            mark["speaker_label"].as_str().unwrap_or_else(|| {
                panic!("case {case:?}: a mark names the speaker who spoke it, got {mark}")
            })
        })
        .collect();
    let spoken: Vec<&str> = items_of(case, &document, PRONUNCIATION)
        .iter()
        .map(|item| item["speaker_label"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(
        speakers,
        vec![spoken[0], spoken[3]],
        "case {case:?}: each mark carries its own utterance's speaker, got {speakers:?} \
         beside {spoken:?}"
    );
}

/// The captions written from the same speech read as the transcript does: the cue the last
/// word of an utterance falls in closes that sentence too.
#[tokio::test]
async fn the_captions_close_the_sentence_the_transcript_closes() {
    let router = emulator();
    given_bucket(&router, BUCKET).await;
    given_bucket(&router, OUTPUT_BUCKET).await;

    let case = "two spoken sentences, captioned";
    let fixture = [
        FixtureUtterance {
            language: Some("en-US"),
            voice: Some("Joanna"),
            words: &["the", "kite", "drifted"],
        },
        FixtureUtterance {
            language: Some("en-US"),
            voice: Some("Joanna"),
            words: &["the", "evening", "was", "quiet"],
        },
    ];
    let name = "sentence-captioned";
    let document = served_transcript(
        &router,
        case,
        name,
        &fixture,
        json!({"Subtitles": {"Formats": ["srt"]}}),
    )
    .await;
    let transcript = document["results"]["transcripts"][0]["transcript"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the document carries its transcript"));

    // The job reports its subtitle file beside the transcript; the captions of it are the
    // lines that are neither an index nor a timing line.
    let job = call(
        &router,
        "GetTranscriptionJob",
        json!({"TranscriptionJobName": name}),
    )
    .await
    .ok(case)["TranscriptionJob"]
        .clone();
    let uri = job["Subtitles"]["SubtitleFileUris"][0]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the job reports its subtitle file, got {job}"));
    let path = object_path(case, uri);
    let (status, body) = s3(&router, "GET", &path, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the reported subtitle file {path} must be served, got HTTP {status}"
    );
    let file = String::from_utf8(body.to_vec())
        .unwrap_or_else(|error| panic!("case {case:?}: a subtitle file is text: {error}"));
    let cues: Vec<&str> = file
        .lines()
        .filter(|line| !line.is_empty() && !line.contains("-->") && line.parse::<i64>().is_err())
        .collect();
    assert_eq!(
        cues.join(" "),
        transcript,
        "case {case:?}: the captions read as the transcript does, got {cues:?} for \
         {transcript:?}"
    );
}
