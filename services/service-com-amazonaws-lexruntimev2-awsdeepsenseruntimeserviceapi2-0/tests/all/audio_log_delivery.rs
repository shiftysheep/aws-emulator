// SPDX-License-Identifier: CC0-1.0

//! The AUDIO a conversation log stores, end to end over HTTP: the object a SPOKEN turn
//! writes into the bucket the addressed alias configures, and the nothing a typed turn
//! writes.
//!
//! The rule asserted here, over a SET of inputs rather than over the one call that showed
//! it: while an alias carries an enabled audio log setting naming an Amazon S3 bucket,
//! EVERY turn served through it whose `inputStream` carried AUDIO stores that audio as one
//! object under the configured prefix — a RIFF/WAVE file of the samples the request carried,
//! named by the id the caller of that turn was answered under (`x-amzn-RequestId`) — and a
//! turn whose stream carried TEXT stores nothing, whatever the setting says, because a typed
//! turn has no audio.
//!
//! The rows differ along the audio encoding the request declares (each of the three linear
//! PCM spellings `requestContentType` lists, at each rate they declare), along the prefix
//! the destination was configured with (a plain one, a nested one, none at all) and along
//! the form of the turn (spoken against typed) — and the companion tests along what the
//! alias configures (an enabled audio setting, a disabled one, text logging alone, no
//! conversation log settings at all).
//!
//! Amazon S3 is mounted beside the two Lex planes on one engine — the way the assembled
//! emulator runs them — because the stored audio is an object of that store, listed and
//! fetched here through Amazon S3's own operations.

use bytes::Bytes;
use serde_json::{json, Value};

use crate::harness::{Emulator, TEST_ALIAS};

/// The locales the fixture bot is built for. The rows below span them, because the key the
/// audio is stored under carries the locale the turn was served in.
const LOCALES: [&str; 2] = ["en_US", "de_DE"];

/// The bucket every destination below stores into, and the ARN an alias is pointed at it
/// by: `S3BucketLogDestination$s3BucketArn` is "the Amazon S3 bucket where the audio log
/// files are stored", and an Amazon S3 bucket ARN carries no Region or account
/// (`arn:aws:s3:::<bucket>`).
const BUCKET: &str = "lex-audio-logs";

/// The three linear PCM spellings `requestContentType` lists, each with the sample rate its
/// parameters declare — from
/// `smithy_query(query="doc", shape="RecognizeUtteranceRequest", member="requestContentType")`:
/// "audio/l16; rate=16000; channels=1", "audio/x-l16; sample-rate=16000; channel-count=1"
/// and "audio/lpcm; sample-rate=8000; sample-size-bits=16; channel-count=1;
/// is-big-endian=false".
const PCM_SPELLINGS: [(&str, u32); 3] = [
    ("audio/l16; rate=16000; channels=1", 16_000),
    ("audio/x-l16; sample-rate=16000; channel-count=1", 16_000),
    (
        "audio/lpcm; sample-rate=8000; sample-size-bits=16; channel-count=1; is-big-endian=false",
        8_000,
    ),
];

/// The `requestContentType` of a TYPED turn: the model's "Text format — `text/plain;
/// charset=utf-8`".
const TEXT_CONTENT_TYPE: &str = "text/plain; charset=utf-8";

/// A tenth of a second of signed 16-bit little-endian mono samples at `rate` — the layout
/// every PCM spelling of `requestContentType` declares.
///
/// What the samples SAY is not this suite's subject: a spoken turn stores the audio it
/// carried whether or not the recogniser hears a reading in it, so the payload is a plain
/// waveform rather than a rendered utterance (what is heard in audio is
/// `tests/all/speech_turn.rs`'s subject).
fn pcm(rate: u32) -> Bytes {
    let samples = usize::try_from(rate).unwrap_or(16_000) / 10;
    Bytes::from(
        (0..samples)
            .flat_map(|index| {
                let value = ((index as f32 * 0.2).sin() * 8_000.0) as i16;
                value.to_le_bytes()
            })
            .collect::<Vec<u8>>(),
    )
}

/// The emulator with the object store, a bot whose locales are built, and the bucket the
/// alias is about to be pointed at.
async fn with_bucket(case: &str) -> (Emulator, String) {
    let emulator = Emulator::with_object_store();
    let bot = emulator.built_bot("AudioLogBot", &LOCALES).await;
    let created = emulator
        .send_object_store("PUT", &format!("/{BUCKET}"))
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the destination bucket must be created, got {} {:?}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    (emulator, bot.bot_id)
}

/// Point the bot's test alias at `logging`, as a client does: `UpdateBotAlias` over the
/// control plane, which "replaces" the alias's configuration with the one it carries.
async fn given_logging(emulator: &Emulator, case: &str, bot_id: &str, logging: Value) {
    let updated = emulator
        .send_control_plane(
            "PUT",
            &format!("/bots/{bot_id}/botaliases/{TEST_ALIAS}"),
            Some(json!({
                "botAliasName": "TestBotAlias",
                "botVersion": "DRAFT",
                "conversationLogSettings": logging,
            })),
        )
        .await;
    assert_eq!(
        updated.status, 202,
        "case {case:?}: UpdateBotAlias must take the conversation log settings, got {} {:?}",
        updated.status,
        String::from_utf8_lossy(&updated.body)
    );
}

/// An enabled audio log setting storing into [`BUCKET`] under `log_prefix`.
fn audio_logging(log_prefix: &str) -> Value {
    json!({
        "audioLogSettings": [{
            "enabled": true,
            "destination": {
                "s3Bucket": {
                    "s3BucketArn": format!("arn:aws:s3:::{BUCKET}"),
                    "logPrefix": log_prefix,
                },
            },
        }],
    })
}

/// Every key the destination bucket holds, as `ListObjectsV2` reports them.
async fn stored_keys(emulator: &Emulator, case: &str) -> Vec<String> {
    let listed = emulator
        .send_object_store("GET", &format!("/{BUCKET}?list-type=2"))
        .await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: the destination bucket must be listable, got {} {:?}",
        listed.status,
        String::from_utf8_lossy(&listed.body)
    );
    let listing = String::from_utf8_lossy(&listed.body).to_string();
    listing
        .split("<Key>")
        .skip(1)
        .filter_map(|tail| tail.split("</Key>").next())
        .map(str::to_string)
        .collect()
}

/// The bytes one stored object holds, as `GetObject` serves them.
async fn stored_object(emulator: &Emulator, case: &str, key: &str) -> Bytes {
    let fetched = emulator
        .send_object_store("GET", &format!("/{BUCKET}/{key}"))
        .await;
    assert_eq!(
        fetched.status, 200,
        "case {case:?}: the stored object {key:?} must be readable, got {}",
        fetched.status
    );
    fetched.body
}

/// Serve one turn whose `inputStream` carries `body` declared as `content_type`, and answer
/// the reply.
async fn turn(
    emulator: &Emulator,
    case: &str,
    bot_id: &str,
    locale: &str,
    session_id: &str,
    body: Bytes,
    content_type: &str,
) -> crate::harness::Reply {
    let path = format!(
        "/bots/{bot_id}/botAliases/{TEST_ALIAS}/botLocales/{locale}/sessions/{session_id}/utterance"
    );
    let reply = emulator
        .send_raw("POST", &path, body, content_type, &[])
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: the turn must be served, got {} {:?}",
        reply.status,
        String::from_utf8_lossy(&reply.body)
    );
    reply
}

/// One row of the storing table: the case's name, the `requestContentType` the turn
/// declares, the prefix the destination is configured with, the locale the turn is served
/// in, and whether that turn is a spoken one. Factored into a `type` so the table's shape has
/// a name of its own.
type Stored = (String, &'static str, &'static str, &'static str, bool);

/// RULE: a turn whose input stream carried AUDIO stores that audio as one object under the
/// prefix the addressed alias configures, named by the id the caller was answered under; a
/// turn whose stream carried TEXT stores nothing.
#[tokio::test]
async fn a_spoken_turn_stores_its_audio_and_a_typed_turn_stores_none() {
    // The rows differ along the audio encoding the request declares, the prefix the
    // destination carries, the locale the turn is served in, and the form of the turn.
    let mut rows: Vec<Stored> = PCM_SPELLINGS
        .iter()
        .zip(["audio", "logs/nested/audio", ""])
        .enumerate()
        .map(|(index, ((content_type, _), prefix))| {
            let locale = LOCALES[index % LOCALES.len()];
            (
                format!(
                    "the spelling {content_type:?} in {locale} under the prefix {prefix:?}"
                ),
                *content_type,
                prefix,
                locale,
                true,
            )
        })
        .collect();
    rows.push((
        "a typed turn under a configured prefix".to_string(),
        TEXT_CONTENT_TYPE,
        "audio",
        LOCALES[0],
        false,
    ));
    rows.push((
        "a typed turn with no prefix".to_string(),
        TEXT_CONTENT_TYPE,
        "",
        LOCALES[1],
        false,
    ));

    for (case, content_type, prefix, locale, spoken) in rows {
        let case = case.as_str();
        let (emulator, bot_id) = with_bucket(case).await;
        given_logging(&emulator, case, &bot_id, audio_logging(prefix)).await;

        let rate = PCM_SPELLINGS
            .iter()
            .find(|(spelling, _)| *spelling == content_type)
            .map_or(16_000, |(_, rate)| *rate);
        let body = if spoken {
            pcm(rate)
        } else {
            Bytes::from_static(b"i would like a pizza")
        };
        let served = turn(
            &emulator,
            case,
            &bot_id,
            locale,
            "audio-log-1",
            body.clone(),
            content_type,
        )
        .await;
        let answered_as = served.header("x-amzn-requestid").unwrap_or_else(|| {
            panic!("case {case:?}: the response must name the request it answers")
        });

        let keys = stored_keys(&emulator, case).await;
        if !spoken {
            assert!(
                keys.is_empty(),
                "case {case:?}: a typed turn carries no audio, so nothing is stored, got {keys:?}"
            );
            continue;
        }
        assert_eq!(
            keys.len(),
            1,
            "case {case:?}: expected exactly one stored object, got {keys:?}"
        );
        let key = &keys[0];
        let expected_prefix = if prefix.is_empty() {
            String::new()
        } else {
            format!("{prefix}/")
        };
        assert!(
            key.contains(&answered_as),
            "case {case:?}: expected the object named for the answered request \
             {answered_as:?}, got {key:?}"
        );
        assert_eq!(
            key,
            &format!("{expected_prefix}{locale}/audio-log-1/{answered_as}.wav"),
            "case {case:?}: expected the conversation's own key, got {key:?}"
        );
        let stored = stored_object(&emulator, case, key).await;
        assert!(
            stored.starts_with(b"RIFF") && stored.len() > body.len(),
            "case {case:?}: expected a RIFF/WAVE file of the audio, got {} byte(s) \
             beginning {:?}",
            stored.len(),
            &stored[..stored.len().min(4)]
        );
        assert!(
            stored.ends_with(&body),
            "case {case:?}: expected the samples the request carried at the end of the \
             file, got {} byte(s)",
            stored.len()
        );
    }
}

/// RULE: storing follows the CONFIGURATION. An alias with no enabled audio log setting
/// naming a bucket this account holds stores nothing for a spoken turn, which is what makes
/// "audio logging is configured" and "audio logging works" two observable states rather than
/// one — and a destination that cannot be written to loses the audio rather than failing a
/// turn the caller has already been answered.
///
/// A destination that is no Amazon S3 bucket ARN at all is not a row here: the model holds
/// `S3BucketLogDestination$s3BucketArn` to the bucket-ARN pattern, so the control plane
/// refuses such a configuration before an alias carries it; what this service makes of a
/// stored value that names no bucket is its own unit test
/// (`state::audio_log::tests::a_destination_is_the_bucket_its_arn_names`).
#[tokio::test]
async fn nothing_is_stored_without_an_enabled_audio_destination() {
    // (case, what the alias configures, whether a spoken turn stores its audio)
    let rows: [(&str, Value, bool); 5] = [
        (
            "an enabled audio destination",
            audio_logging("audio"),
            true,
        ),
        (
            "the audio setting turned off",
            json!({
                "audioLogSettings": [{
                    "enabled": false,
                    "destination": {
                        "s3Bucket": {
                            "s3BucketArn": format!("arn:aws:s3:::{BUCKET}"),
                            "logPrefix": "audio",
                        },
                    },
                }],
            }),
            false,
        ),
        (
            "a bucket the account does not hold",
            json!({
                "audioLogSettings": [{
                    "enabled": true,
                    "destination": {
                        "s3Bucket": {
                            "s3BucketArn": "arn:aws:s3:::lex-audio-elsewhere",
                            "logPrefix": "audio",
                        },
                    },
                }],
            }),
            false,
        ),
        (
            "text logging alone",
            json!({
                "textLogSettings": [{
                    "enabled": true,
                    "destination": {
                        "cloudWatch": {
                            "cloudWatchLogGroupArn":
                                "arn:aws:logs:us-east-1:123456789012:log-group:/lex/turns",
                            "logPrefix": "turns",
                        },
                    },
                }],
            }),
            false,
        ),
        ("no conversation log settings at all", json!({}), false),
    ];

    for (case, logging, stores) in rows {
        let (emulator, bot_id) = with_bucket(case).await;
        given_logging(&emulator, case, &bot_id, logging).await;

        turn(
            &emulator,
            case,
            &bot_id,
            LOCALES[0],
            "audio-log-2",
            pcm(16_000),
            PCM_SPELLINGS[0].0,
        )
        .await;

        let keys = stored_keys(&emulator, case).await;
        assert_eq!(
            keys.len(),
            usize::from(stores),
            "case {case:?}: expected {} stored object(s), got {keys:?}",
            usize::from(stores)
        );
    }
}

/// RULE: every turn stores its own object. Two spoken turns of one conversation are two
/// objects, each named by the id its own caller was answered under, so a client holding one
/// response reads the audio of that turn and not of the other.
#[tokio::test]
async fn each_turn_stores_its_own_audio_under_its_own_request_id() {
    let case = "two spoken turns of one conversation";
    let (emulator, bot_id) = with_bucket(case).await;
    given_logging(&emulator, case, &bot_id, audio_logging("audio")).await;

    let mut answered: Vec<String> = Vec::new();
    for rate in [16_000_u32, 8_000] {
        let content_type = PCM_SPELLINGS
            .iter()
            .find(|(_, spelling_rate)| *spelling_rate == rate)
            .map(|(content_type, _)| *content_type)
            .expect("each rate has a spelling");
        let served = turn(
            &emulator,
            case,
            &bot_id,
            LOCALES[0],
            "audio-log-3",
            pcm(rate),
            content_type,
        )
        .await;
        answered.push(
            served
                .header("x-amzn-requestid")
                .expect("every response names the request it answers"),
        );
    }
    assert_ne!(
        answered[0], answered[1],
        "case {case:?}: two calls are two requests, got {answered:?}"
    );

    let keys = stored_keys(&emulator, case).await;
    assert_eq!(
        keys.len(),
        2,
        "case {case:?}: expected one stored object per turn, got {keys:?}"
    );
    for request_id in &answered {
        assert!(
            keys.iter().any(|key| key.contains(request_id)),
            "case {case:?}: expected an object named for {request_id:?}, got {keys:?}"
        );
    }
}
