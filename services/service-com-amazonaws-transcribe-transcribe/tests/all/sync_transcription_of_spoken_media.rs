// SPDX-License-Identifier: CC0-1.0

//! `TranscribeAudio` over audio THIS EMULATOR SPOKE, end to end over the wire: the
//! speaking service synthesises an utterance, the audio is uploaded into the emulator's
//! own Amazon S3 exactly as a caller uploads one, and the synchronous transcription is
//! asked for the words of that stored object.
//!
//! THE RULE THESE ROWS ASSERT: a 200 answer to a request whose `Media` resolves to audio
//! carrying intelligible speech carries that speech —
//! `TranscribeAudioResults$Transcript` is "The full text of your transcript" and `$Items`
//! "The words and punctuation in your transcript, with timing and any labels you
//! requested", and a `SyncItem` is "A word or punctuation mark" whose `StartTime` and
//! `EndTime` are "The time, in seconds from the start of your audio, when this item"
//! starts and ends (`smithy_query(query="shape",
//! shape="TranscribeAudioResults,SyncItem")`). So the answer holds one item per spoken
//! word, carrying the stretch of audio it is spoken over, one item closing the sentence
//! and carrying no times, and a `Transcript` that is the same reading as text.
//!
//! WHY THE SPEAKING SERVICE IS MOUNTED HERE: the two services meet in the AUDIO and
//! nowhere else — the transcription holds no request, name or record of the speaker's,
//! only the bytes somebody uploaded — so the only way to assert that an emulated
//! speak-then-transcribe workflow keeps its words is to let one service produce the media
//! the other reads. The formats below are the ones whose ENCODING keeps no samples for a
//! frame to ride in (`mp3`, `ogg_opus`), which is why they carry what the speech says in
//! their own container metadata; the format that keeps the samples is asserted over
//! fixtures written the same way (`crate::transcribed_speech`).
//!
//! The rows differ along what the rule generalises over: which container the audio is in,
//! what sample rate it was spoken at, how many words it says and whether those words
//! include a figure.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use crate::media_object_resolution::{given_object, s3};
use crate::transcription_jobs::{dispatch, Reply};

/// The Region every call here is signed for, and the one Amazon S3 places a bucket created
/// with no `LocationConstraint` in.
const REGION: &str = "us-east-1";

/// The bucket the spoken audio is uploaded into.
const BUCKET: &str = "example-spoken-media";

/// The voice that speaks every row, one of the catalog's US English voices.
const VOICE: &str = "Joanna";

/// The language told to the transcription: a base language code, as `SyncLanguage` spells
/// one, and the language the voice above speaks.
const LANGUAGE: &str = "en";

/// The punctuation mark that closes the sentence of each row's reading.
const SENTENCE_PUNCTUATION: &str = ".";

/// One emulator: the transcription, the object store and the speaking service on ONE
/// shared engine, which is what the assembled router mounts them on.
///
/// `pub(crate)`, with [`spoken`] beside it: the suite over the DOCUMENT a synchronous
/// transcription writes to Amazon S3 (`crate::sync_transcript_object_document`) needs the
/// same three services and the same spoken audio, so the pair is assembled once here.
pub(crate) fn emulator() -> Arc<MultiServiceRouter> {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_transcribe_transcribe::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_polly_parrot_v1::EmulatedService::new(Arc::clone(&engine)),
    );
    Arc::new(router)
}

/// The audio the speaking service answers for `text` in `format` at `rate`: one
/// `SynthesizeSpeech` call (restJson1, `POST /v1/speech`), whose body IS the stream.
///
/// `pub(crate)` for the reason [`emulator`] gives.
pub(crate) async fn spoken(
    emulator: &MultiServiceRouter,
    case: &str,
    text: &str,
    format: &str,
    rate: &str,
) -> Vec<u8> {
    let body = json!({
        "Text": text,
        "VoiceId": VOICE,
        "OutputFormat": format,
        "SampleRate": rate,
    })
    .to_string();
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://polly.{REGION}.amazonaws.com/v1/speech"))
        .header("host", format!("polly.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 \
             Credential=AKIDEXAMPLE/20260101/us-east-1/polly/aws4_request, \
             SignedHeaders=host, Signature=0000",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body))
        .expect("the request builds");
    let response = emulator.dispatch(request).await;
    let status = response.status().as_u16();
    assert_eq!(
        status,
        200,
        "case {case:?}: the speaking service must answer with audio, got HTTP {status} \
         with body {:?}",
        String::from_utf8_lossy(response.body())
    );
    let audio = response.body().to_vec();
    assert!(
        !audio.is_empty(),
        "case {case:?}: the answered stream must carry bytes"
    );
    audio
}

/// One row: the text spoken, the container it is spoken into, and the words a transcript
/// of that audio must carry.
struct Row {
    /// What this row varies, named in every assertion it fails.
    case: &'static str,
    /// The key the row's audio is uploaded under.
    key: &'static str,
    /// The `OutputFormat` the audio is spoken into, and the `MediaFormat` a transcription
    /// detects for it.
    format: &'static str,
    media_format: &'static str,
    /// The sample rate the audio is spoken at, as the speaking service spells one.
    rate: &'static str,
    /// The text handed to the speaking service.
    text: &'static str,
    /// The words the audio says, in the order it says them — spelled out rather than
    /// computed from the text, so the expectation is stated.
    words: &'static [&'static str],
}

/// The rows.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a sentence with a figure in it, spoken into mp3",
            key: "spoken/order.mp3",
            format: "mp3",
            media_format: "mp3",
            rate: "22050",
            text: "Please send 12 boxes to the north office today.",
            words: &[
                "Please", "send", "12", "boxes", "to", "the", "north", "office", "today",
            ],
        },
        Row {
            case: "the same sentence at another rate the format documents",
            key: "spoken/order-16k.mp3",
            format: "mp3",
            media_format: "mp3",
            rate: "16000",
            text: "Please send 12 boxes to the north office today.",
            words: &[
                "Please", "send", "12", "boxes", "to", "the", "north", "office", "today",
            ],
        },
        Row {
            case: "one word, spoken into mp3",
            key: "spoken/one-word.mp3",
            format: "mp3",
            media_format: "mp3",
            rate: "22050",
            text: "Today.",
            words: &["Today"],
        },
        Row {
            case: "a sentence spoken into the other container that keeps no samples",
            key: "spoken/order.opus",
            format: "ogg_opus",
            media_format: "ogg",
            rate: "48000",
            text: "Please send the report to the office today.",
            words: &["Please", "send", "the", "report", "to", "the", "office", "today"],
        },
    ]
}

/// `TranscribeAudio` over the stored object `key`.
async fn transcribe(emulator: &MultiServiceRouter, key: &str) -> Reply {
    dispatch(
        emulator,
        "TranscribeAudio",
        json!({
            "Language": LANGUAGE,
            "Media": {"MediaFileUri": format!("s3://{BUCKET}/{key}")},
        }),
        Some(REGION),
    )
    .await
}

/// RULE: the words of the audio are the words of the transcript, and the reading is closed
/// with its punctuation — one item per spoken word carrying the stretch of audio it is
/// spoken over, and one carrying the mark and no times.
#[tokio::test]
async fn a_synchronous_transcription_carries_the_speech_of_the_audio_it_was_handed() {
    let emulator = emulator();

    for row in rows() {
        let audio = spoken(&emulator, row.case, row.text, row.format, row.rate).await;
        given_object(&emulator, BUCKET, row.key, &audio).await;
        // The upload really is the audio: the object store serves the same bytes back.
        let (status, served) = s3(&emulator, "GET", &format!("/{BUCKET}/{}", row.key), &[]).await;
        assert_eq!(
            status, 200,
            "case {:?}: the uploaded audio must be served back, got HTTP {status}",
            row.case
        );
        assert_eq!(
            served.len(),
            audio.len(),
            "case {:?}: the stored object is the audio that was spoken",
            row.case
        );

        let reply = transcribe(&emulator, row.key).await;
        let body = reply.ok(row.case);
        let answered = &body["TranscriptResponse"];
        assert_eq!(
            answered["Metadata"]["MediaFormat"].as_str(),
            Some(row.media_format),
            "case {:?}: expected the container the audio is in, got {:?}",
            row.case,
            answered["Metadata"]
        );

        let expected_text = format!("{}{SENTENCE_PUNCTUATION}", row.words.join(" "));
        assert_eq!(
            answered["Results"]["Transcript"].as_str(),
            Some(expected_text.as_str()),
            "case {:?}: expected the spoken words as text, got {:?}",
            row.case,
            answered["Results"]
        );

        let items = answered["Results"]["Items"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the result carries an items list, got {:?}",
                    row.case, answered["Results"]
                )
            });
        assert_eq!(
            items.len(),
            row.words.len() + 1,
            "case {:?}: expected one item a word and one closing the sentence, got \
             {items:?}",
            row.case
        );
        let mut previous = 0.0f64;
        for (index, (item, word)) in items.iter().zip(row.words).enumerate() {
            assert_eq!(
                item["Content"].as_str(),
                Some(*word),
                "case {:?}: item {index} must carry the word spoken there, got {item}",
                row.case
            );
            assert_eq!(
                item["Id"].as_i64(),
                Some(index as i64),
                "case {:?}: item {index} reports its position, got {item}",
                row.case
            );
            let start = time(row.case, item, "StartTime");
            let end = time(row.case, item, "EndTime");
            assert!(
                start >= previous && end > start,
                "case {:?}: item {index} must be timed after the one before it and last, \
                 got {start} to {end} after {previous}",
                row.case
            );
            previous = start;
        }
        let closing = items.last().expect("the items carry the closing mark");
        assert_eq!(
            closing["Content"].as_str(),
            Some(SENTENCE_PUNCTUATION),
            "case {:?}: the reading is closed with its punctuation, got {closing}",
            row.case
        );
        assert!(
            closing["StartTime"].is_null() && closing["EndTime"].is_null(),
            "case {:?}: a punctuation mark is spoken over no stretch of audio, got \
             {closing}",
            row.case
        );
        assert_eq!(
            closing["Id"].as_i64(),
            Some(row.words.len() as i64),
            "case {:?}: the closing mark holds the last position, got {closing}",
            row.case
        );
    }
}

/// RULE: a transcription reports the speech the AUDIO carried and invents none — audio
/// this emulator did not speak into carries no word, so the same call over it answers the
/// empty reading with both members present.
#[tokio::test]
async fn audio_that_says_nothing_is_transcribed_to_nothing() {
    let emulator = emulator();
    // The same container, spoken into by nobody: the framing of an MPEG stream with no
    // declaration of speech in it at all.
    let mut silent: Vec<u8> = vec![0xFF, 0xFB, 0x90, 0xC0];
    silent.resize(4_096, 0);
    given_object(&emulator, BUCKET, "spoken/silence.mp3", &silent).await;

    let reply = transcribe(&emulator, "spoken/silence.mp3").await;
    let body = reply.ok("audio nobody spoke into");
    assert_eq!(
        body["TranscriptResponse"]["Results"],
        json!({"Transcript": "", "Items": []}),
        "a transcription that recovered nothing answers the empty reading, got {:?}",
        body["TranscriptResponse"]
    );
}

/// The seconds one item's time member reports.
fn time(case: &str, item: &Value, member: &str) -> f64 {
    item[member].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected a {member} in seconds, got {item}")
    })
}
