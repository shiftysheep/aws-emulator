// SPDX-License-Identifier: CC0-1.0

//! The SPEECH a finished job's transcript document carries, end to end over the wire: the
//! media is uploaded into this emulator's own Amazon S3, a job is started over it, the
//! family's reader is polled until the job is finished and the document is fetched from
//! the location that reader reported.
//!
//! THE RULE THESE ROWS ASSERT: a transcription job's output document holds the SPEECH of
//! the media it processed — `Transcript$TranscriptFileUri` is "The Amazon S3 location of
//! your transcript. You can use this URI to access or download your transcript"
//! (`smithy_query(query="doc", shape="Transcript", member="TranscriptFileUri")`, and
//! `MedicalTranscript$TranscriptFileUri` says the same of its own) — so
//! `results.transcripts[0].transcript` is the words the audio carries, read as the
//! sentences the utterances are, `results.items` holds one entry per token (a word, with
//! the stretch of audio it is spoken over, or the mark that closes an utterance) in audio
//! order, and `results.audio_segments` segments those items by utterance. Media this
//! service can recover no speech from transcribes to an empty result, never an invented
//! one.
//!
//! WHERE THE WORDS IN THE MEDIA COME FROM: this emulator's own speech carries what it is
//! saying in the least significant bit of each sample
//! (`service_common::spoken_audio`, the one place that frame is laid out), so the rows
//! here write their media the way the speaking service writes its `pcm` stream and the job
//! reads it back out of the samples. That the SPEAKING service really writes such a stream
//! is asserted where both services are mounted
//! (`core/router/tests/all/transcribe_recovers_the_speech_polly_synthesised.rs`).
//!
//! The rows differ along what the rule generalises over: how many words the media carries
//! (one, a whole dictated sentence, none at all), what those words are (letters, digits
//! and mixed case), how many utterances the recording was spliced from (one, two) and
//! which family transcribes it (`StartTranscriptionJob` and
//! `StartMedicalTranscriptionJob`, the two whose output is the batch-transcription
//! envelope).
//!
//! The emulator mounted here holds the Amazon S3 service beside Transcribe on ONE shared
//! engine, which is what the assembled router does, and the harness is the
//! media-resolution suite's (`crate::media_object_resolution`) with the job-output suite's
//! poll and location reading (`crate::job_output_objects`), rather than a second one.

use serde_json::{json, Value};

use crate::job_output_objects::{finished_job, object_path, Family, Row, OUTPUT_BUCKET};
use crate::media_object_resolution::{call, emulator, given_bucket, given_object, s3, BUCKET};

/// The rate the media of every row is sampled at: one of the rates
/// `MediaSampleRateHertz` models (`@range(min: 8000, max: 48000)`), and the one a clinical
/// dictation is usually recorded at.
///
/// `pub(crate)`: the suite over what a custom vocabulary makes a job RECOGNISE
/// (`crate::custom_vocabulary_recognition`) writes its media through this suite's own
/// writer ([`media_bytes`]) rather than a second one.
pub(crate) const SAMPLE_RATE: u32 = 16_000;

/// How many samples one utterance of a row's media lasts: 1.5 s at [`SAMPLE_RATE`], which
/// is room for a frame of words several times over.
const UTTERANCE_SAMPLES: usize = 24_000;

/// How long one word of a row's media is spoken for, in milliseconds, and how far apart
/// two words begin — the timeline the recording carries, which the items must report.
const WORD_MS: u64 = 350;
const WORD_STEP_MS: u64 = 400;

/// The two families whose finished job serves the batch-transcription envelope, each with
/// the job names the rows start under.
const FAMILIES: [Family; 2] = [Family::Transcription, Family::Medical];

/// One row: the media's utterances, the words they carry together, and the names the two
/// families' jobs over that media are started under.
struct Case {
    /// What this row varies, named in every assertion it fails.
    case: &'static str,
    /// The key the row's media is staged under.
    key: &'static str,
    /// One job name per entry of [`FAMILIES`], in that order.
    names: [&'static str; 2],
    /// The utterances the recording is spliced from, each a list of words.
    utterances: &'static [&'static [&'static str]],
    /// Every word the recording carries, in audio order — spelled out rather than
    /// flattened, so the expectation is stated and not computed the way the code is.
    words: &'static [&'static str],
    /// The text the document must report for the whole recording: each utterance read as
    /// the sentence it is, spelled out for the same reason [`Case::words`] is.
    reading: &'static str,
}

/// The rows.
fn rows() -> Vec<Case> {
    vec![
        Case {
            case: "a one-word dictation",
            key: "speech/one-word.wav",
            names: ["speech-one-word", "medical-one-word"],
            utterances: &[&["metformin"]],
            words: &["metformin"],
            reading: "metformin.",
        },
        Case {
            case: "a dictated sentence, with a dosage in digits",
            key: "speech/dictation.wav",
            names: ["speech-dictation", "medical-dictation"],
            utterances: &[&[
                "Patient",
                "takes",
                "metformin",
                "500",
                "milligrams",
                "twice",
                "daily",
            ]],
            words: &[
                "Patient",
                "takes",
                "metformin",
                "500",
                "milligrams",
                "twice",
                "daily",
            ],
            reading: "Patient takes metformin 500 milligrams twice daily.",
        },
        Case {
            case: "a recording spliced from two utterances",
            key: "speech/spliced.wav",
            names: ["speech-spliced", "medical-spliced"],
            utterances: &[
                &["Patient", "takes", "metformin"],
                &["for", "type", "2", "diabetes"],
            ],
            words: &["Patient", "takes", "metformin", "for", "type", "2", "diabetes"],
            reading: "Patient takes metformin. for type 2 diabetes.",
        },
        Case {
            case: "a recording nothing spoke into",
            key: "speech/silence.wav",
            names: ["speech-wordless", "medical-wordless"],
            utterances: &[&[]],
            words: &[],
            reading: "",
        },
    ]
}

/// One utterance of a fixture recording: what it declares about itself and what it says.
///
/// A speaker writes all three into the samples it emits
/// (`service_common::spoken_audio::SpokenSpeech`), so a fixture that stands for audio this
/// emulator spoke declares them the same way.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FixtureUtterance<'a> {
    /// The language the utterance is spoken in, as the speaker declares it.
    pub(crate) language: Option<&'a str>,
    /// The voice that speaks it.
    pub(crate) voice: Option<&'a str>,
    /// Its words, in the order they are spoken.
    pub(crate) words: &'a [&'a str],
}

impl<'a> FixtureUtterance<'a> {
    /// An utterance of `words` that declares nothing else about itself.
    pub(crate) fn of(words: &'a [&'a str]) -> Self {
        Self {
            language: None,
            voice: None,
            words,
        }
    }
}

/// One utterance's samples: a waveform of [`UTTERANCE_SAMPLES`] samples with the
/// utterance's speech written into their least significant bits, the way the speaking
/// service writes its `pcm` stream.
fn utterance_pcm(case: &str, utterance: &FixtureUtterance<'_>) -> Vec<u8> {
    let mut pcm: Vec<u8> = (0..UTTERANCE_SAMPLES)
        .flat_map(|index| (((index as f32 * 0.03).sin() * 8_000.0) as i16).to_le_bytes())
        .collect();
    if utterance.words.is_empty() {
        return pcm;
    }
    let speech = service_common::spoken_audio::SpokenSpeech {
        language: utterance.language.map(str::to_string),
        voice: utterance.voice.map(str::to_string),
        words: utterance
            .words
            .iter()
            .enumerate()
            .map(|(index, text)| service_common::spoken_audio::SpokenWord {
                text: (*text).to_string(),
                start_ms: index as u64 * WORD_STEP_MS,
                end_ms: index as u64 * WORD_STEP_MS + WORD_MS,
            })
            .collect(),
    };
    assert!(
        service_common::spoken_audio::write_speech_into_pcm16le(&mut pcm, &speech),
        "case {case:?}: the fixture utterance has room for its words"
    );
    pcm
}

/// The media object a row is pointed at: its utterances spliced one after another into a
/// single-channel 16-bit RIFF/WAVE file, which is what a caller uploads.
///
/// `pub(crate)` for the reason [`SAMPLE_RATE`] gives.
pub(crate) fn media_bytes(case: &str, utterances: &[&[&str]]) -> Vec<u8> {
    let declared: Vec<FixtureUtterance<'_>> = utterances
        .iter()
        .map(|words| FixtureUtterance::of(words))
        .collect();
    declared_media_bytes(case, &declared)
}

/// The media object of a recording whose utterances DECLARE what they are
/// ([`FixtureUtterance`]) — the language they are spoken in and the voice that speaks
/// them — spliced into one file the same way [`media_bytes`] splices its own.
pub(crate) fn declared_media_bytes(case: &str, utterances: &[FixtureUtterance<'_>]) -> Vec<u8> {
    let spliced: Vec<u8> = utterances
        .iter()
        .flat_map(|utterance| utterance_pcm(case, utterance))
        .collect();
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut file = std::io::Cursor::new(Vec::new());
    {
        let mut writer = hound::WavWriter::new(&mut file, spec).expect("the WAVE writer opens");
        for pair in spliced.as_chunks::<2>().0 {
            writer
                .write_sample(i16::from_le_bytes(*pair))
                .expect("a sample is written");
        }
        writer.finalize().expect("the WAVE file is finalised");
    }
    file.into_inner()
}

/// The transcript document the finished job of `family` over `row`'s media serves.
async fn served_document(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &Case,
    family: Family,
    name: &'static str,
) -> Value {
    let mut request = family.start_request(name);
    request["Media"] = json!({"MediaFileUri": format!("s3://{BUCKET}/{}", row.key)});
    request["MediaSampleRateHertz"] = json!(SAMPLE_RATE);
    request["MediaFormat"] = json!("wav");
    request["OutputBucketName"] = json!(OUTPUT_BUCKET);
    request["OutputKey"] = json!(format!("transcripts/{name}.json"));
    call(router, family.start(), request).await.ok(row.case);

    let poll = Row {
        case: row.case,
        family,
        name,
        output: || json!({}),
        buckets: &[],
        locations: 1,
    };
    let job = finished_job(router, &poll).await;
    let locations = family.reported_locations(&job);
    assert_eq!(
        locations.len(),
        1,
        "case {:?}: a finished job of {family:?} reports its one transcript, got \
         {locations:?}",
        row.case
    );
    let path = object_path(row.case, &locations[0]);
    let (status, body) = s3(router, "GET", &path, &[]).await;
    assert_eq!(
        status, 200,
        "case {:?}: the reported location {path} must serve the transcript, got HTTP \
         {status} with body {:?}",
        row.case,
        String::from_utf8_lossy(&body)
    );
    serde_json::from_slice(&body).unwrap_or_else(|error| {
        panic!(
            "case {:?}: the transcript at {path} is JSON: {error}, got {:?}",
            row.case,
            String::from_utf8_lossy(&body)
        )
    })
}

/// The seconds a transcript document's own time member reports.
fn at(case: &str, item: &Value, member: &str) -> f64 {
    item[member]
        .as_str()
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a {member} in seconds, got {item}")
        })
}

/// The words the media carries are the words the transcript carries, for either family.
#[tokio::test]
async fn a_finished_jobs_transcript_carries_the_speech_of_its_media() {
    let router = emulator();
    given_bucket(&router, BUCKET).await;
    given_bucket(&router, OUTPUT_BUCKET).await;

    for row in &rows() {
        given_object(&router, BUCKET, row.key, &media_bytes(row.case, row.utterances)).await;
        for (family, name) in FAMILIES.iter().zip(row.names) {
            let case = format!("{} over {family:?}", row.case);
            let document = served_document(&router, row, *family, name).await;
            let results = &document["results"];

            assert_eq!(
                results["transcripts"][0]["transcript"].as_str(),
                Some(row.reading),
                "case {case:?}: expected the spoken words read as sentences, got {results}"
            );
            let items = results["items"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: results carries an items list, got {results}"));
            // One audio segment per utterance that carried words, and one closing
            // punctuation item per such utterance beside the one item a word is.
            let spoken_utterances = row
                .utterances
                .iter()
                .filter(|words| !words.is_empty())
                .count();
            let spoken_items: Vec<&Value> = items
                .iter()
                .filter(|item| item["type"].as_str() == Some("pronunciation"))
                .collect();
            let marks: Vec<&Value> = items
                .iter()
                .filter(|item| item["type"].as_str() == Some("punctuation"))
                .collect();
            assert_eq!(
                (spoken_items.len(), marks.len(), items.len()),
                (
                    row.words.len(),
                    spoken_utterances,
                    row.words.len() + spoken_utterances
                ),
                "case {case:?}: expected one item per spoken word and one closing mark per \
                 utterance, got {items:?}"
            );
            for (index, mark) in marks.iter().enumerate() {
                assert_eq!(
                    (
                        mark["alternatives"][0]["content"].as_str(),
                        mark.get("start_time"),
                        mark.get("end_time"),
                    ),
                    (Some("."), None, None),
                    "case {case:?}: mark {index} closes a sentence and is spoken over no \
                     audio, got {mark}"
                );
            }
            let mut previous = 0.0f64;
            for (index, (item, word)) in spoken_items.iter().zip(row.words).enumerate() {
                assert_eq!(
                    item["alternatives"][0]["content"].as_str(),
                    Some(*word),
                    "case {case:?}: item {index} must carry the word spoken there, got {item}"
                );
                assert_eq!(
                    item["type"].as_str(),
                    Some("pronunciation"),
                    "case {case:?}: item {index} stands for a spoken word, got {item}"
                );
                let start = at(&case, item, "start_time");
                let end = at(&case, item, "end_time");
                assert!(
                    start >= previous && end > start,
                    "case {case:?}: item {index} must be timed after the one before it \
                     and last, got {start} to {end} after {previous}"
                );
                previous = start;
            }
            let segments = results["audio_segments"].as_array().unwrap_or_else(|| {
                panic!("case {case:?}: results carries an audio_segments list, got {results}")
            });
            assert_eq!(
                segments.len(),
                spoken_utterances,
                "case {case:?}: expected one segment per spoken utterance, got {segments:?}"
            );
            let covered: usize = segments
                .iter()
                .map(|segment| {
                    segment["items"]
                        .as_array()
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: a segment lists its items, got {segment}")
                        })
                        .len()
                })
                .sum();
            assert_eq!(
                covered,
                items.len(),
                "case {case:?}: every item belongs to a segment, got {segments:?}"
            );
        }
    }
}

/// A recording spliced from two utterances keeps them in AUDIO ORDER, and the second one
/// is timed from where it begins in the stream rather than from zero.
#[tokio::test]
async fn spliced_utterances_are_transcribed_in_audio_order() {
    let router = emulator();
    given_bucket(&router, BUCKET).await;
    given_bucket(&router, OUTPUT_BUCKET).await;
    let row = Case {
        case: "two utterances, the second spliced behind the first",
        key: "speech/ordered.wav",
        names: ["speech-ordered", "medical-ordered"],
        utterances: &[&["above", "drifted"], &["orange", "kite"]],
        words: &["above", "drifted", "orange", "kite"],
        reading: "above drifted. orange kite.",
    };
    given_object(&router, BUCKET, row.key, &media_bytes(row.case, row.utterances)).await;

    let document = served_document(&router, &row, Family::Transcription, row.names[0]).await;
    let results = &document["results"];
    // The WORDS, in the order the audio holds them: the mark closing each utterance is a
    // token of the document too, which the row's own reading states.
    let spoken_items: Vec<&Value> = results["items"]
        .as_array()
        .expect("an items list")
        .iter()
        .filter(|item| item["type"].as_str() == Some("pronunciation"))
        .collect();
    let spoken: Vec<&str> = spoken_items
        .iter()
        .filter_map(|item| item["alternatives"][0]["content"].as_str())
        .collect();
    assert_eq!(
        spoken, row.words,
        "case {:?}: expected the audio order, got {spoken:?}",
        row.case
    );
    assert_eq!(
        results["transcripts"][0]["transcript"].as_str(),
        Some(row.reading),
        "case {:?}: each utterance reads as the sentence it is, got {results}",
        row.case
    );

    // The first utterance lasts 1.5 s, so the second one's words are timed from there.
    let second = spoken_items[2];
    let start = at(row.case, second, "start_time");
    assert!(
        start >= 1.5,
        "case {:?}: the spliced utterance is timed from where it begins in the stream, \
         got {start}",
        row.case
    );
    let segments = results["audio_segments"]
        .as_array()
        .expect("an audio_segments list");
    assert_eq!(
        segments.len(),
        2,
        "case {:?}: two utterances are two segments, got {segments:?}",
        row.case
    );
    assert_eq!(
        segments[1]["transcript"].as_str(),
        Some("orange kite."),
        "case {:?}: the second segment carries its own words, got {}",
        row.case,
        segments[1]
    );
}

/// A medical transcription job in any language other than US English is refused with the
/// service's own sentence for that error class — fixed text, naming neither the code the
/// request sent nor the one it had to send.
#[tokio::test]
async fn a_medical_job_in_another_language_is_refused_with_the_services_sentence() {
    let router = emulator();
    given_bucket(&router, BUCKET).await;
    given_object(
        &router,
        BUCKET,
        "speech/refused.wav",
        &media_bytes("the refused rows' media", &[&["dictation"]]),
    )
    .await;
    given_bucket(&router, OUTPUT_BUCKET).await;

    // Every language a request could ask medical transcription for instead: an English
    // locale, a non-English one, and one with no English at all.
    for (index, language) in ["en-GB", "en-AU", "es-US", "de-DE", "ja-JP"]
        .iter()
        .enumerate()
    {
        let case = format!("a medical transcription job in {language}");
        let name = format!("refused-language-{index}");
        let refused = call(
            &router,
            "StartMedicalTranscriptionJob",
            json!({
                "MedicalTranscriptionJobName": name,
                "LanguageCode": language,
                "Media": {"MediaFileUri": format!("s3://{BUCKET}/speech/refused.wav")},
                "OutputBucketName": OUTPUT_BUCKET,
                "Specialty": "PRIMARYCARE",
                "Type": "DICTATION",
            }),
        )
        .await;
        refused.refused(&case, 400, "BadRequestException");
        assert_eq!(
            refused.error_message(&case),
            "Medical transcription isn't supported in this language. Check the list of \
             supported languages and try your request again.",
            "case {case:?}: the refusal carries the service's own sentence"
        );

        // A refused start stored nothing, so the name it asked for is unknown.
        call(
            &router,
            "GetMedicalTranscriptionJob",
            json!({"MedicalTranscriptionJobName": name}),
        )
        .await
        .refused(&case, 400, "BadRequestException");
    }
}
