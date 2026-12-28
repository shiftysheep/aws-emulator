// SPDX-License-Identifier: CC0-1.0

//! The LAYERS a finished job's transcript document carries over the word stream, end to
//! end over the wire: the media is uploaded into this emulator's own Amazon S3, a job is
//! started over it, the reader is polled until the job is finished and every document the
//! job reports is fetched from the location it reported.
//!
//! Four rules, each a layer a request ASKS for over the speech the media carried (the word
//! stream itself is `crate::transcribed_speech`'s subject):
//!
//! 1. AUTOMATIC LANGUAGE IDENTIFICATION answers with the language of the MEDIA: a job
//!    started with `IdentifyLanguage` reports the language its audio is spoken in, narrowed
//!    to the `LanguageOptions` the request allowed ("Including LanguageOptions restricts
//!    IdentifyLanguage to only the language options that you specify"), together with its
//!    `IdentifiedLanguageScore` — and the transcript document names that same language.
//! 2. SPEAKER PARTITIONING names the speakers the recording holds: a job started with
//!    `Settings.ShowSpeakerLabels` serves `results.speaker_labels` and labels every item of
//!    the speech with the speaker that spoke it, so a recording spliced from two voices
//!    changes speaker exactly where the voice changes.
//! 3. SUBTITLES are the same speech as captions: a job started with `Subtitles.Formats`
//!    serves one file per format, each holding one cue per caption segment, numbered from
//!    `Subtitles.OutputStartIndex`, whose text reads as the transcript does.
//! 4. CONTENT REDACTION takes the personally identifiable information out: a job started
//!    with `ContentRedaction` serving both transcripts has the spoken number in the
//!    unredacted one and `[PII]` in its place in the redacted one.
//!
//! The media of every row is written the way the speaking service writes its `pcm` stream,
//! declaring the language it is spoken in and the voice that speaks it
//! (`service_common::spoken_audio`), through the fixture writer of
//! `crate::transcribed_speech`; the emulator, the staged objects and the poll are that
//! suite's harness rather than a second one.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_output_objects::{finished_job, object_path, Family, Row, OUTPUT_BUCKET};
use crate::media_object_resolution::{call, emulator, given_bucket, given_object, s3, BUCKET};
use crate::transcribed_speech::{declared_media_bytes, FixtureUtterance, SAMPLE_RATE};

/// Start the transcription job `name` with `members` merged into it, over the media at
/// `key`, and answer the job its reader reports once it has finished.
async fn finished_transcription_job(
    router: &MultiServiceRouter,
    case: &str,
    name: &'static str,
    key: &str,
    members: Value,
) -> Value {
    let mut request = json!({
        "TranscriptionJobName": name,
        "Media": {"MediaFileUri": format!("s3://{BUCKET}/{key}")},
        "MediaSampleRateHertz": SAMPLE_RATE,
        "MediaFormat": "wav",
        "OutputBucketName": OUTPUT_BUCKET,
    });
    for (member, value) in members.as_object().expect("the row's members are an object") {
        request[member] = value.clone();
    }
    call(router, "StartTranscriptionJob", request)
        .await
        .ok(case);
    finished_job(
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
    .await
}

/// The body served at the reported location `uri`.
async fn served_bytes(router: &MultiServiceRouter, case: &str, uri: &str) -> Vec<u8> {
    let path = object_path(case, uri);
    let (status, body) = s3(router, "GET", &path, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the reported location {path} must serve its document, got HTTP \
         {status} with body {:?}",
        String::from_utf8_lossy(&body)
    );
    body.to_vec()
}

/// The transcript document served at `uri`.
async fn served_document(router: &MultiServiceRouter, case: &str, uri: &str) -> Value {
    let body = served_bytes(router, case, uri).await;
    serde_json::from_slice(&body).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: the transcript at {uri} is JSON: {error}, got {:?}",
            String::from_utf8_lossy(&body)
        )
    })
}

/// The language the transcript document `document` names as its own: the `language_code`
/// its `results` carry, which is the language the transcript is written in.
fn document_language(case: &str, document: &Value) -> String {
    document["results"]["language_code"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a language_code, got {document}"))
        .to_string()
}

/// RULE 1: the language a job IDENTIFIED is the language the audio of its media is spoken
/// in, narrowed to the options the request allowed, and the transcript document names that
/// same language.
///
/// The rows differ along what the rule generalises over: which language the recording is
/// spoken in (four of them, in three scripts), whether the options list the exact code or
/// another variant of the same language, where in the list that option sits, and how many
/// options there are.
#[tokio::test]
async fn an_identified_language_is_the_one_the_media_speaks() {
    let router = emulator();
    given_bucket(&router, BUCKET).await;
    given_bucket(&router, OUTPUT_BUCKET).await;

    /// case, the job name, the language the recording declares, its words, the options the
    /// request allows, the code the job must report.
    type LanguageRow = (
        &'static str,
        &'static str,
        &'static str,
        &'static [&'static str],
        &'static [&'static str],
        &'static str,
    );
    let rows: &[LanguageRow] = &[
        (
            "German speech among four options",
            "identified-german",
            "de-DE",
            &["Der", "Schlüssel", "liegt", "hinter", "dem", "Haus"],
            &["en-US", "de-DE", "ja-JP", "es-US"],
            "de-DE",
        ),
        (
            "Japanese speech, the last option",
            "identified-japanese",
            "ja-JP",
            &["鍵", "は", "家", "の", "後ろ", "に", "あります"],
            &["en-US", "de-DE", "ja-JP"],
            "ja-JP",
        ),
        (
            "Spanish speech, the first option",
            "identified-spanish",
            "es-US",
            &["La", "llave", "está", "detrás", "de", "la", "casa"],
            &["es-US", "en-US"],
            "es-US",
        ),
        (
            "US English speech",
            "identified-english",
            "en-US",
            &["the", "key", "is", "behind", "the", "house"],
            &["en-US", "fr-FR"],
            "en-US",
        ),
        (
            "speech in one variant of a language the options allow another variant of",
            "identified-variant",
            "en-GB",
            &["the", "key", "is", "behind", "the", "house"],
            &["es-US", "en-AU"],
            "en-AU",
        ),
    ];

    for (index, (case, name, declared, words, options, expected)) in rows.iter().enumerate() {
        let key = format!("identified/{index}.wav");
        given_object(
            &router,
            BUCKET,
            &key,
            &declared_media_bytes(
                case,
                &[FixtureUtterance {
                    language: Some(declared),
                    voice: Some("Fixture"),
                    words,
                }],
            ),
        )
        .await;
        let job = finished_transcription_job(
            &router,
            case,
            name,
            &key,
            json!({"IdentifyLanguage": true, "LanguageOptions": options}),
        )
        .await;
        assert_eq!(
            job["LanguageCode"].as_str(),
            Some(*expected),
            "case {case:?}: expected the language the media speaks, got {job}"
        );
        assert!(
            job["IdentifiedLanguageScore"].as_f64().is_some(),
            "case {case:?}: an identified language carries its confidence, got {job}"
        );
        let uri = job["Transcript"]["TranscriptFileUri"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a finished job reports its transcript"));
        let document = served_document(&router, case, uri).await;
        assert_eq!(
            document_language(case, &document),
            *expected,
            "case {case:?}: the document names the identified language, got {document}"
        );
    }
}

/// RULE 2: the speakers of a transcript are the voices the recording holds, so a recording
/// spliced from two voices changes speaker exactly where the voice changes, and one read by
/// a single voice holds one speaker.
#[tokio::test]
async fn speaker_labels_name_the_voices_the_recording_holds() {
    let router = emulator();
    given_bucket(&router, BUCKET).await;
    given_bucket(&router, OUTPUT_BUCKET).await;

    /// case, the job name, the voice of each utterance, the words of each, how many
    /// speakers the transcript must hold.
    type SpeakerRow = (
        &'static str,
        &'static str,
        &'static [&'static str],
        &'static [&'static [&'static str]],
        usize,
    );
    let rows: &[SpeakerRow] = &[
        (
            "two voices spliced once",
            "speakers-two-voices",
            &["Joanna", "Joanna", "Matthew"],
            &[
                &["the", "kite", "drifted"],
                &["above", "the", "harbor"],
                &["and", "the", "evening", "was", "quiet"],
            ],
            2,
        ),
        (
            "one voice reading the whole recording",
            "speakers-one-voice",
            &["Joanna", "Joanna"],
            &[&["the", "kite", "drifted"], &["above", "the", "harbor"]],
            1,
        ),
    ];

    for (index, (case, name, voices, utterances, speakers)) in rows.iter().enumerate() {
        let key = format!("speakers/{index}.wav");
        let fixture: Vec<FixtureUtterance<'_>> = voices
            .iter()
            .zip(utterances.iter())
            .map(|(voice, words)| FixtureUtterance {
                language: Some("en-US"),
                voice: Some(voice),
                words,
            })
            .collect();
        given_object(&router, BUCKET, &key, &declared_media_bytes(case, &fixture)).await;
        let job = finished_transcription_job(
            &router,
            case,
            name,
            &key,
            json!({
                "LanguageCode": "en-US",
                "Settings": {"ShowSpeakerLabels": true, "MaxSpeakerLabels": 2}
            }),
        )
        .await;
        let uri = job["Transcript"]["TranscriptFileUri"]
            .as_str()
            .expect("a finished job reports its transcript");
        let document = served_document(&router, case, uri).await;
        let labels = &document["results"]["speaker_labels"];
        assert_eq!(
            labels["speakers"].as_u64(),
            Some(*speakers as u64),
            "case {case:?}: expected {speakers} speaker(s), got {labels}"
        );
        let segments = labels["segments"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the partition lists its segments, got {labels}"));
        assert_eq!(
            segments.len(),
            utterances.len(),
            "case {case:?}: expected one segment per stretch of speech, got {segments:?}"
        );
        // Every item of the speech carries the speaker that spoke it, and the sequence of
        // those labels changes exactly as often as the voice does.
        let spoken: Vec<&str> = document["results"]["items"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the results list their items"))
            .iter()
            .map(|item| {
                item["speaker_label"].as_str().unwrap_or_else(|| {
                    panic!("case {case:?}: every item names its speaker, got {item}")
                })
            })
            .collect();
        let changes = spoken.windows(2).filter(|pair| pair[0] != pair[1]).count();
        let voice_changes = voices.windows(2).filter(|pair| pair[0] != pair[1]).count();
        assert_eq!(
            changes, voice_changes,
            "case {case:?}: the speaker changes where the voice does, got {spoken:?}"
        );
    }
}

/// RULE 3: a subtitle file carries one cue per caption segment of the same speech the
/// transcript holds — SubRip numbered from the start index the request asked for, WebVTT
/// behind its signature line — so a recording of several stretches of speech captions as
/// several cues.
#[tokio::test]
async fn subtitle_files_carry_the_cues_of_the_transcript() {
    let router = emulator();
    given_bucket(&router, BUCKET).await;
    given_bucket(&router, OUTPUT_BUCKET).await;

    let sentences: &[&[&str]] = &[
        &["the", "kite", "drifted", "above", "the", "harbor"],
        &["the", "evening", "was", "quiet"],
        &["an", "orange", "sail", "crossed", "the", "bay"],
        &["the", "tide", "turned", "slowly"],
    ];
    for (index, (start_index, name)) in [(0i64, "subtitled-from-zero"), (1, "subtitled-from-one")]
        .into_iter()
        .enumerate()
    {
        let case = format!("four spoken sentences, numbered from {start_index}");
        let key = format!("subtitles/{index}.wav");
        let fixture: Vec<FixtureUtterance<'_>> = sentences
            .iter()
            .map(|words| FixtureUtterance {
                language: Some("en-US"),
                voice: Some("Joanna"),
                words,
            })
            .collect();
        given_object(&router, BUCKET, &key, &declared_media_bytes(&case, &fixture)).await;
        let job = finished_transcription_job(
            &router,
            &case,
            name,
            &key,
            json!({
                "LanguageCode": "en-US",
                "Subtitles": {"Formats": ["srt", "vtt"], "OutputStartIndex": start_index}
            }),
        )
        .await;
        let document = served_document(
            &router,
            &case,
            job["Transcript"]["TranscriptFileUri"]
                .as_str()
                .expect("a finished job reports its transcript"),
        )
        .await;
        let transcript = document["results"]["transcripts"][0]["transcript"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the document carries its transcript"))
            .to_string();

        let uris = job["Subtitles"]["SubtitleFileUris"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the job reports its subtitle files, got {job}"));
        assert_eq!(
            uris.len(),
            2,
            "case {case:?}: both requested formats are reported, got {uris:?}"
        );
        for (format, uri) in ["srt", "vtt"].iter().zip(uris) {
            let case = format!("{case} ({format})");
            let body = served_bytes(
                &router,
                &case,
                uri.as_str().expect("a reported location is a URI"),
            )
            .await;
            let file = String::from_utf8(body)
                .unwrap_or_else(|error| panic!("case {case:?}: a subtitle file is text: {error}"));
            if *format == "vtt" {
                assert!(
                    file.starts_with("WEBVTT"),
                    "case {case:?}: a WebVTT file opens with its signature, got {file:?}"
                );
            }
            // One cue per caption segment: the `-->` line is what makes a block a cue,
            // whichever format spells its timestamps.
            let cues: Vec<&str> = file.lines().filter(|line| line.contains("-->")).collect();
            assert!(
                cues.len() >= sentences.len(),
                "case {case:?}: expected a cue per spoken sentence, got {cues:?}"
            );
            // The text of the cues reads as the transcript does: every line that is
            // neither a timestamp, an index nor the signature is cue text.
            let spoken: Vec<&str> = file
                .lines()
                .filter(|line| {
                    !line.is_empty()
                        && !line.contains("-->")
                        && !line.starts_with("WEBVTT")
                        && line.parse::<i64>().is_err()
                })
                .collect();
            assert_eq!(
                spoken.join(" "),
                transcript,
                "case {case:?}: the cues carry the transcript, got {spoken:?}"
            );
            if *format == "srt" {
                let first = file
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .parse::<i64>()
                    .unwrap_or_else(|error| {
                        panic!("case {case:?}: a SubRip file opens with its index: {error}")
                    });
                assert_eq!(
                    first, start_index,
                    "case {case:?}: the first cue is numbered from the start index, got {first}"
                );
            }
        }
    }
}

/// RULE 5: a request that asks for speaker partitioning without saying how many speakers to
/// partition into is refused with the service's own sentence for that condition — fixed
/// text naming the two members, carrying no request value.
#[tokio::test]
async fn speaker_partitioning_without_its_ceiling_is_refused_with_the_services_sentence() {
    let router = emulator();
    given_bucket(&router, BUCKET).await;
    given_object(
        &router,
        BUCKET,
        "refused/speech.wav",
        &declared_media_bytes(
            "the refused rows' media",
            &[FixtureUtterance::of(&["dictation"])],
        ),
    )
    .await;

    let case = "speaker labeling asked for with no MaxSpeakerLabels";
    let refused = call(
        &router,
        "StartTranscriptionJob",
        json!({
            "TranscriptionJobName": "speaker-labels-no-max",
            "LanguageCode": "en-US",
            "Media": {"MediaFileUri": format!("s3://{BUCKET}/refused/speech.wav")},
            "Settings": {"ShowSpeakerLabels": true}
        }),
    )
    .await;
    refused.refused(case, 400, "BadRequestException");
    assert_eq!(
        refused.error_message(case),
        crate::settings_co_requirements::SPEAKER_PARTITIONING_REFUSAL,
        "case {case:?}: the refusal carries the service's own wording for that condition, \
         got {:?}",
        refused.error_message(case)
    );

    // Nothing was started: the name the refused request named holds no job.
    call(
        &router,
        "GetTranscriptionJob",
        json!({"TranscriptionJobName": "speaker-labels-no-max"}),
    )
    .await
    .refused(case, 400, "BadRequestException");
}

/// RULE 4: a job that asked for both transcripts serves the words as they were spoken at
/// its unredacted location and the same transcript with the personally identifiable
/// information taken out at its redacted one.
#[tokio::test]
async fn a_redacted_transcript_takes_out_the_information_the_speech_carried() {
    let router = emulator();
    given_bucket(&router, BUCKET).await;
    given_bucket(&router, OUTPUT_BUCKET).await;

    let case = "a dictated telephone number and an address";
    let key = "redaction/spoken-number.wav";
    given_object(
        &router,
        BUCKET,
        key,
        &declared_media_bytes(
            case,
            &[FixtureUtterance {
                language: Some("en-US"),
                voice: Some("Joanna"),
                words: &[
                    "my", "number", "is", "two", "zero", "six", "five", "five", "five", "zero",
                    "one", "four", "seven",
                ],
            }],
        ),
    )
    .await;
    let job = finished_transcription_job(
        &router,
        case,
        "redacted-number",
        key,
        json!({
            "LanguageCode": "en-US",
            "ContentRedaction": {
                "RedactionType": "PII",
                "RedactionOutput": "redacted_and_unredacted"
            }
        }),
    )
    .await;

    let plain = served_document(
        &router,
        case,
        job["Transcript"]["TranscriptFileUri"]
            .as_str()
            .expect("the unredacted transcript is reported"),
    )
    .await;
    let redacted = served_document(
        &router,
        case,
        job["Transcript"]["RedactedTranscriptFileUri"]
            .as_str()
            .expect("the redacted transcript is reported"),
    )
    .await;

    let plain_text = plain["results"]["transcripts"][0]["transcript"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let redacted_text = redacted["results"]["transcripts"][0]["transcript"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    // The number the audio dictated digit by digit is written as those digits, which is how
    // a transcript of English writes a spoken number.
    let digits = plain_text.chars().filter(char::is_ascii_digit).count();
    assert!(
        digits >= 7,
        "case {case:?}: the unredacted transcript carries the spoken number, got \
         {plain_text:?}"
    );
    assert!(
        redacted_text.contains("[PII]"),
        "case {case:?}: the redacted transcript takes the number out, got {redacted_text:?}"
    );
    assert!(
        redacted_text.chars().filter(char::is_ascii_digit).count() == 0,
        "case {case:?}: no digit of the number survives redaction, got {redacted_text:?}"
    );
    // The words around it are the same in both: redaction takes out the information, not
    // the transcript.
    for word in ["my", "number", "is"] {
        assert!(
            plain_text.contains(word) && redacted_text.contains(word),
            "case {case:?}: expected {word:?} in both transcripts, got {plain_text:?} and \
             {redacted_text:?}"
        );
    }
}
