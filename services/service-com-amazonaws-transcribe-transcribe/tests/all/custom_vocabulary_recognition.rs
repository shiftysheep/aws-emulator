// SPDX-License-Identifier: CC0-1.0

//! What naming a custom vocabulary CHANGES about a job's transcript, end to end over the
//! wire: the same media object transcribed twice — once by a job that applies no custom
//! vocabulary, once by a job that names one — and the two documents compared.
//!
//! THE RULE THESE ROWS ASSERT: transcribing is recognising, so a job's transcript carries
//! the words its recogniser holds for the language it transcribes — that language's base
//! word set, EXTENDED by the terms of the custom vocabulary the job applies.
//! `Settings$VocabularyName` is "The name of the custom vocabulary you want to use in your
//! transcription job request" and a vocabulary's terms are "all desired terms" a create
//! listed, in ONE language, since "a custom vocabulary can only be used to transcribe files
//! in the same language as the custom vocabulary" (`smithy_query(query="doc",
//! shape="Settings", member="VocabularyName")`, `smithy_query(query="doc",
//! shape="CreateVocabularyRequest", member="Phrases")` and that shape's `LanguageCode`). So
//! a term the base word set does not hold — a made-up product or drug name — is ABSENT
//! from the transcript of a job that applies no vocabulary and PRESENT in the transcript of
//! a job over the same audio that applies a READY vocabulary of the job's own language
//! listing it, while the words of the language around it are carried either way.
//!
//! The rows differ along what the rule generalises over: which invented term the audio
//! carries and how it is written (one made-up word, another of a different shape, a made-up
//! term spoken as two words and listed as the hyphenated phrase a vocabulary spells one
//! with), how often it is spoken, and whether the vocabulary the job names is one it may
//! apply at all (one recorded in the job's language, one recorded in another).
//!
//! The media is written the way the speaking service writes its stream
//! (`service_common::spoken_audio`, through `crate::transcribed_speech::media_bytes`, the
//! one writer of a row's media), and the emulator is the shared harness
//! (`crate::transcription_jobs::Transcribe::with_object_store`), which mounts the Amazon S3
//! this emulator serves beside Transcribe on one engine.

use serde_json::{json, Value};

use crate::job_output_objects::{object_path, OUTPUT_BUCKET};
use crate::media_object_resolution::{s3, BUCKET};
use crate::transcribed_speech::{media_bytes, SAMPLE_RATE};
use crate::transcription_jobs::Transcribe;

/// One row: the media's words, the vocabulary a second job over that same media applies,
/// and the transcript each of the two jobs must serve.
struct Row {
    /// What this row varies, named in every assertion it fails.
    case: &'static str,
    /// The key the row's media is staged under.
    key: &'static str,
    /// The words the recording carries, in audio order.
    spoken: &'static [&'static str],
    /// The terms the row's custom vocabulary lists.
    phrases: &'static [&'static str],
    /// The language that vocabulary's terms are recorded in.
    vocabulary_language: &'static str,
    /// The transcript the job applying NO custom vocabulary must serve — spelled out
    /// rather than computed the way the code is.
    without_vocabulary: &'static str,
    /// The transcript the job that NAMES the vocabulary must serve.
    with_vocabulary: &'static str,
}

/// The language every job here transcribes.
const JOB_LANGUAGE: &str = "en-US";

/// The mark a transcript closes the sentence an utterance is with, which every row's
/// expected text ends in: the rows state the WORDS, and the document reads them as a
/// sentence.
const SENTENCE_PUNCTUATION: &str = ".";

/// The rows.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a made-up product name, spoken twice",
            key: "vocabulary/product.wav",
            spoken: &[
                "Our", "newest", "product", "is", "called", "Zorvexa", "and", "the", "whole",
                "team", "really", "loves", "Zorvexa",
            ],
            phrases: &["Zorvexa"],
            vocabulary_language: JOB_LANGUAGE,
            without_vocabulary: "Our newest product is called and the whole team really loves",
            with_vocabulary: "Our newest product is called Zorvexa and the whole team really \
                              loves Zorvexa",
        },
        Row {
            case: "a made-up drug name in a dictation, beside a dosage in digits",
            key: "vocabulary/dictation.wav",
            spoken: &[
                "Patient",
                "takes",
                "Trevomycin",
                "500",
                "milligrams",
                "twice",
                "daily",
            ],
            phrases: &["Trevomycin"],
            vocabulary_language: JOB_LANGUAGE,
            without_vocabulary: "Patient takes 500 milligrams twice daily",
            with_vocabulary: "Patient takes Trevomycin 500 milligrams twice daily",
        },
        Row {
            case: "a made-up term spoken as two words, listed as one hyphenated phrase",
            key: "vocabulary/phrase.wav",
            spoken: &["we", "ship", "Zorvexa", "Plus", "today"],
            phrases: &["Zorvexa-Plus"],
            vocabulary_language: JOB_LANGUAGE,
            without_vocabulary: "we ship Plus today",
            with_vocabulary: "we ship Zorvexa Plus today",
        },
        Row {
            case: "a vocabulary listing the term, recorded in another language",
            key: "vocabulary/other-language.wav",
            spoken: &["the", "team", "prefers", "Quindalor", "today"],
            phrases: &["Quindalor"],
            vocabulary_language: "es-ES",
            // A vocabulary "can only be used to transcribe files in the same language as
            // the custom vocabulary", so naming this one adds nothing to the word set of
            // an English job and both arms transcribe alike.
            without_vocabulary: "the team prefers today",
            with_vocabulary: "the team prefers today",
        },
    ]
}

/// The transcript document the finished job `name` serves, fetched from the location that
/// job reports — the canonical workflow: start, poll, then GET what the job named.
async fn served_transcript(harness: &Transcribe, case: &str, name: &str) -> Value {
    let job = harness
        .job_settled(
            "GetTranscriptionJob",
            "TranscriptionJobName",
            "TranscriptionJob",
            "TranscriptionJobStatus",
            name,
            None,
        )
        .await;
    assert_eq!(
        job["TranscriptionJobStatus"],
        json!("COMPLETED"),
        "case {case:?}: a job the service found nothing wrong with must complete, got {job:?}"
    );
    let location = job["Transcript"]["TranscriptFileUri"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: a finished job reports its transcript location, got {job:?}")
        });
    let path = object_path(case, location);
    let (status, body) = s3(&harness.router, "GET", &path, &[]).await;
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

/// Start a transcription job over `key` under `name`, applying `vocabulary` when one is
/// named, and answer the transcript its finished job serves.
async fn transcript_of(
    harness: &Transcribe,
    case: &str,
    name: &str,
    key: &str,
    vocabulary: Option<&str>,
) -> Value {
    let mut request = json!({
        "TranscriptionJobName": name,
        "LanguageCode": JOB_LANGUAGE,
        "MediaFormat": "wav",
        "MediaSampleRateHertz": SAMPLE_RATE,
        "Media": {"MediaFileUri": format!("s3://{BUCKET}/{key}")},
        "OutputBucketName": OUTPUT_BUCKET,
        "OutputKey": format!("transcripts/{name}.json"),
    });
    if let Some(vocabulary) = vocabulary {
        request["Settings"] = json!({"VocabularyName": vocabulary});
    }
    harness
        .call("StartTranscriptionJob", request)
        .await
        .ok(case);
    served_transcript(harness, case, name).await
}

/// The words a transcript document's items carry, in document order — the per-token half
/// of the same answer its `transcripts[0].transcript` states.
///
/// The PRONUNCIATION items: a transcript closes each utterance with a punctuation item of
/// its own, which is a mark the document writes rather than a word the recogniser heard.
fn item_words(case: &str, document: &Value) -> Vec<String> {
    document["results"]["items"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: a transcript carries an items list, got {document:?}")
        })
        .iter()
        .filter(|item| item["type"].as_str() == Some("pronunciation"))
        .filter_map(|item| item["alternatives"][0]["content"].as_str())
        .map(str::to_string)
        .collect()
}

/// The text a transcript document reports for the whole recording.
fn transcript_text(case: &str, document: &Value) -> String {
    document["results"]["transcripts"][0]["transcript"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: a transcript carries its text, got {document:?}")
        })
        .to_string()
}

/// A term the base word set does not hold reaches a transcript only through a custom
/// vocabulary the job may apply, and the words of the language around it reach it either
/// way.
#[tokio::test]
async fn a_custom_vocabulary_decides_which_terms_a_transcript_can_carry() {
    let harness = Transcribe::with_object_store();
    harness.given_bucket(BUCKET).await;
    harness.given_bucket(OUTPUT_BUCKET).await;

    for (index, row) in rows().iter().enumerate() {
        harness
            .given_object(BUCKET, row.key, &media_bytes(row.case, &[row.spoken]))
            .await;
        let vocabulary = format!("recognition-vocabulary-{index}");
        harness
            .call(
                "CreateVocabulary",
                json!({
                    "VocabularyName": vocabulary,
                    "LanguageCode": row.vocabulary_language,
                    "Phrases": row.phrases,
                }),
            )
            .await
            .ok(row.case);
        // "If the state is READY, you can use the custom vocabulary in a
        // StartTranscriptionJob request": the caller waits out the build before it names
        // the vocabulary in a start.
        harness.vocabulary_ready(&vocabulary, None).await;

        let plain_case = format!("{}, with no custom vocabulary", row.case);
        let plain = transcript_of(
            &harness,
            &plain_case,
            &format!("recognition-plain-{index}"),
            row.key,
            None,
        )
        .await;
        let tuned_case = format!("{}, applying the custom vocabulary", row.case);
        let tuned = transcript_of(
            &harness,
            &tuned_case,
            &format!("recognition-tuned-{index}"),
            row.key,
            Some(&vocabulary),
        )
        .await;

        for (case, document, expected) in [
            (&plain_case, &plain, row.without_vocabulary),
            (&tuned_case, &tuned, row.with_vocabulary),
        ] {
            let text = transcript_text(case, document);
            assert_eq!(
                text,
                format!("{expected}{SENTENCE_PUNCTUATION}"),
                "case {case:?}: expected the words this job could recognise, got {text:?}"
            );
            // The document's items are the same answer per token, so a term absent from
            // the text is absent from the items too.
            let words = item_words(case, document);
            assert_eq!(
                words.join(" "),
                expected,
                "case {case:?}: expected one item per recognised word, got {words:?}"
            );
        }
    }
}

/// The SAME media transcribed by the two jobs: the only difference between the arms is the
/// vocabulary one of them names, so a row that recovers the term in both arms, or in
/// neither, is a vocabulary that changed nothing.
#[tokio::test]
async fn the_two_arms_of_one_recording_differ_only_by_the_vocabulary() {
    let harness = Transcribe::with_object_store();
    harness.given_bucket(BUCKET).await;
    harness.given_bucket(OUTPUT_BUCKET).await;

    let row = &rows()[0];
    let term = row.phrases[0];
    harness
        .given_object(BUCKET, row.key, &media_bytes(row.case, &[row.spoken]))
        .await;
    harness
        .call(
            "CreateVocabulary",
            json!({
                "VocabularyName": "recognition-observable",
                "LanguageCode": JOB_LANGUAGE,
                "Phrases": row.phrases,
            }),
        )
        .await
        .ok(row.case);
    harness.vocabulary_ready("recognition-observable", None).await;

    let plain = transcript_of(
        &harness,
        "the arm applying no vocabulary",
        "observable-plain",
        row.key,
        None,
    )
    .await;
    let tuned = transcript_of(
        &harness,
        "the arm applying the vocabulary",
        "observable-tuned",
        row.key,
        Some("recognition-observable"),
    )
    .await;

    let plain_text = transcript_text("the arm applying no vocabulary", &plain);
    let tuned_text = transcript_text("the arm applying the vocabulary", &tuned);
    assert!(
        !plain_text.contains(term),
        "expected the invented term absent without a vocabulary, got {plain_text:?}"
    );
    assert!(
        tuned_text.contains(term),
        "expected the invented term present once the vocabulary lists it, got {tuned_text:?}"
    );
    assert_ne!(
        plain_text, tuned_text,
        "expected the two arms to differ, got {plain_text:?} for both"
    );
    // Only the term differs: every other word of the recording is carried by both arms.
    for word in row.spoken.iter().filter(|word| **word != term) {
        assert!(
            plain_text.contains(*word) && tuned_text.contains(*word),
            "expected {word:?} in both arms, got {plain_text:?} and {tuned_text:?}"
        );
    }
}
