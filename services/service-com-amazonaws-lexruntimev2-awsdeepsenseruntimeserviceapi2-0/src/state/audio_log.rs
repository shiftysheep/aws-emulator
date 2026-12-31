// SPDX-License-Identifier: CC0-1.0

//! The AUDIO one SPOKEN turn stores in the object destination the addressed alias
//! configures.
//!
//! `AudioLogSetting$enabled` "determines whether audio logs are stored" for an alias and
//! its destination is "an Amazon S3 bucket for logging audio conversations"
//! (`S3BucketLogDestination`), under "the S3 prefix to assign to audio log files"
//! (`S3BucketLogDestination$logPrefix`). So the destination is the ALIAS's, exactly as the
//! CloudWatch Logs destination of the text half is
//! ([`super::conversation_log`]): one alias of a bot can store the audio of its
//! conversations while another stores none, and a turn's audio follows the alias it was
//! addressed through.
//!
//! What is stored is the AUDIO of the turn, which only a turn that CARRIED audio has:
//! `RecognizeUtterance`'s `inputStream` holds "user input in PCM or Opus audio format or
//! text format as described in the requestContentType parameter", so a turn whose stream
//! was text — and every turn of the sibling `RecognizeText`, which carries no stream at
//! all — has no audio to store and stores nothing, whatever the setting says. That is the
//! whole of the rule: an audio turn writes one object per configured destination, a typed
//! turn writes none.
//!
//! The object is a RIFF/WAVE file of the samples the request carried, so what a reader of
//! the bucket fetches is the utterance the caller spoke rather than a document about it. It
//! is NAMED by the id the caller of that turn was answered under — the `x-amzn-RequestId` of
//! that very response, held in scope for the whole walk by this service's front door
//! (`crate::service`) — because that id is what correlates a response a client holds with
//! the audio of the turn it answers; the rest of the key is the locale the turn was served
//! in and the conversation it belongs to, under the configured prefix, while the bot and the
//! alias are the destination's own, since audio logging is configured on one alias.
//!
//! The write is made THROUGH THIS EMULATOR, over the in-process transport the framework
//! hands this crate, into the Amazon S3 it mounts
//! ([`::service_common::vended_logs::delivered_object_body_wherever_it_lives`]): what a
//! client reads back with `ListObjectsV2` and `GetObject` is the object this turn stored.
//! It is BEST EFFORT, as every vended-logs delivery is — a bucket the account has since
//! deleted, or a write Amazon S3 refuses, loses the audio and is traced rather than
//! failing a turn the caller has already been answered.

use std::io::Cursor;

use service_com_amazonaws_lexmodelsv2_lexmodelbuildingservicev2 as lexmodels;

use super::speech::recognition::LinearPcm;
use super::SessionKey;

/// The `aws.api#service$arnNamespace` an Amazon S3 bucket ARN carries, which is what the
/// configured destination is read as a bucket through.
const S3_ARN_NAMESPACE: &str = "s3";

/// The most audio destinations one turn stores to.
///
/// `ConversationLogSettings$audioLogSettings` is a list a client fills, and every entry of
/// it costs this turn one write, so the work one turn can be made to do is bounded here —
/// the same bound the text half holds its destinations to. Well past the one bucket a bot
/// alias is configured with in practice.
const MAX_LOG_DESTINATIONS: usize = 4;

/// The most bytes of audio one turn stores.
///
/// The payload is caller-supplied and the model bounds it nowhere, so the work one turn can
/// make this delivery do is bounded here. A turn carrying more is not stored at all rather
/// than stored truncated: half an utterance is not the audio of the turn, and a reader of
/// the bucket would have no way to tell the two apart.
const MAX_LOGGED_AUDIO_BYTES: usize = 8 * 1024 * 1024;

/// What a stored audio object's name ends with, and the media type it declares: the object
/// IS a RIFF/WAVE file of the samples the turn carried, which is the form a reader of an
/// audio log fetches and plays.
const WAVE_SUFFIX: &str = "wav";
/// See [`WAVE_SUFFIX`].
const WAVE_MEDIA_TYPE: &str = "audio/wav";

/// How many bits a sample of a stored file carries.
///
/// Every linear PCM spelling `requestContentType` lists is 16-bit, and a request stating the
/// one other size this service reads samples at (8 bits) is stored at this size too, each
/// sample widened into it — so one stored file has one form whatever the request declared,
/// and the waveform is the one the caller sent.
const STORED_SAMPLE_BITS: u16 = 16;

/// Where one turn's audio goes: the bucket and the prefix the alias configured.
#[derive(Debug, Clone)]
pub struct AudioDestination {
    /// The bucket, read off the configured `s3BucketArn`.
    pub bucket: String,
    /// The configured `logPrefix`: "the S3 prefix to assign to audio log files".
    pub log_prefix: String,
}

/// The audio logging one bot alias is configured with: every destination a spoken turn
/// served through it stores to.
#[derive(Debug, Clone)]
pub struct AudioLogging {
    destinations: Vec<AudioDestination>,
}

/// The audio logging the alias `bot_alias_id` of `bot_id` configures, or `None` where it
/// configures none that this turn can store to.
///
/// Every level of the setting is optional, and only an ENABLED entry whose destination names
/// a bucket is a destination at all: an alias with no conversation log settings, with text
/// settings alone, with the audio setting turned off, or naming something that is no Amazon
/// S3 bucket ARN stores nothing — which is what a client that configured none observes.
///
/// Resolved from the CONTROL PLANE's own record of the alias, the way the text half resolves
/// its log groups ([`super::conversation_log::text_logging`]): the destination is the
/// alias's, so it is read where the alias lives.
pub fn audio_logging<Eng: Send + Sync + 'static>(
    engine: &Eng,
    bot_id: &str,
    bot_alias_id: &str,
) -> Option<AudioLogging> {
    let control_plane = lexmodels::state::service_state(engine)?;
    let control_plane = control_plane.lock();
    let alias = control_plane
        .bot_aliases
        .get(&lexmodels::state::bot_alias_key(bot_id, bot_alias_id))?;
    let destinations: Vec<AudioDestination> = alias
        .conversation_log_settings
        .as_ref()?
        .audio_log_settings
        .iter()
        .flatten()
        .filter(|setting| setting.enabled)
        .filter_map(|setting| destination(&setting.destination.s3_bucket))
        .take(MAX_LOG_DESTINATIONS)
        .collect();
    (!destinations.is_empty()).then_some(AudioLogging { destinations })
}

/// The destination one configured audio entry names, or `None` where it names no bucket at
/// all.
///
/// The bucket is read off the ARN the setting carries, because that ARN is what the account
/// pointed the alias at. An Amazon S3 ARN names the bucket as its whole resource field and
/// carries no Region (`arn:aws:s3:::<bucket>`), which is why the write below is addressed at
/// the endpoint that serves a bucket wherever it lives.
fn destination(
    configured: &lexmodels::ops::types::S3BucketLogDestination,
) -> Option<AudioDestination> {
    let arn = configured.s3_bucket_arn.trim();
    let resource = ::service_common::arn::parse_of(arn, S3_ARN_NAMESPACE)?.resource;
    let bucket = resource.split('/').next().unwrap_or_default().trim();
    (!bucket.is_empty()).then(|| AudioDestination {
        bucket: bucket.to_string(),
        log_prefix: configured.log_prefix.clone(),
    })
}

/// STORE this turn's audio in every destination the addressed alias configures.
///
/// `request_id` is the id the caller of this turn is answered under, which the object is
/// named by; `layout` is the sample layout `requestContentType` declared, which is how the
/// bytes the request carried are read into the file that is stored.
///
/// Call it with no state guard held: it awaits the writes. A turn whose stream carried no
/// linear PCM reaches this not at all — the caller decides that from the format of the
/// stream, which is the one fact that makes a turn a spoken one.
pub async fn log_audio(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    logging: &AudioLogging,
    key: &SessionKey,
    request_id: &str,
    layout: LinearPcm,
    audio: Vec<u8>,
) {
    if audio.is_empty() {
        return;
    }
    if audio.len() > MAX_LOGGED_AUDIO_BYTES {
        ::tracing::warn!(
            session_id = %key.session_id,
            bytes = audio.len(),
            "this turn carries more audio than one object of a conversation log holds, so \
             none was stored"
        );
        return;
    }
    // Writing the file is bounded but CPU-bound work over the whole payload, so it runs on
    // the blocking pool rather than on the worker serving this request — the same stage the
    // turn's own recognition runs on, so no other caller's request waits behind a stored
    // utterance and this one stays cancellable.
    let written = ::tokio::task::spawn_blocking(move || wave(layout, &audio)).await;
    let file = match written {
        Ok(Some(file)) => file,
        answered => {
            ::tracing::warn!(
                session_id = %key.session_id,
                stopped = answered.is_err(),
                "this turn's audio could not be written as an audio file, so none was stored"
            );
            return;
        }
    };
    for destination in &logging.destinations {
        let object = object_key(destination, key, request_id);
        let stored = ::service_common::vended_logs::delivered_object_body_wherever_it_lives(
            ctx,
            &destination.bucket,
            &object,
            file.clone(),
            Some(WAVE_MEDIA_TYPE),
        )
        .await;
        if !stored {
            ::tracing::warn!(
                bucket = %destination.bucket,
                object = %object,
                "the bucket this alias's audio log settings name did not take the turn's \
                 audio"
            );
        }
    }
}

/// The audio `audio` carries, laid out as `layout` declares it, as the RIFF/WAVE file the
/// stored object is — or `None` for a layout whose samples cannot be read.
///
/// The container is written by the maintained RIFF/WAVE writer rather than by a header
/// assembled here, and what goes into it is the samples the request carried, in the order
/// they arrived and at the rate and channel count it declared: a reader of the bucket
/// fetches the utterance the caller spoke. The two sample sizes this service reads
/// (`crate::state::speech::recognition`) are both stored at [`STORED_SAMPLE_BITS`], the
/// eight-bit one widened into it, so one stored file has one form.
fn wave(layout: LinearPcm, audio: &[u8]) -> Option<Vec<u8>> {
    let spec = ::hound::WavSpec {
        channels: layout.channel_count.max(1),
        sample_rate: layout.sample_rate,
        bits_per_sample: STORED_SAMPLE_BITS,
        sample_format: ::hound::SampleFormat::Int,
    };
    let mut file = Cursor::new(Vec::new());
    {
        let mut writer = ::hound::WavWriter::new(&mut file, spec).ok()?;
        match layout.sample_size_bits {
            16 => {
                for sample in audio.as_chunks::<2>().0 {
                    let value = if layout.big_endian {
                        i16::from_be_bytes(*sample)
                    } else {
                        i16::from_le_bytes(*sample)
                    };
                    writer.write_sample(value).ok()?;
                }
            }
            // One byte per sample, signed as this service reads it, widened to the stored
            // size by the step between the two: the waveform is the caller's.
            8 => {
                for sample in audio {
                    let value = i16::from(i8::from_be_bytes([*sample])) * 256;
                    writer.write_sample(value).ok()?;
                }
            }
            // No other size is read out of a request at all, so there is nothing to store.
            _ => return None,
        }
        writer.finalize().ok()?;
    }
    Some(file.into_inner())
}

/// The key one turn's audio is stored under.
///
/// It BEGINS with the configured prefix — "the S3 prefix to assign to audio log files" — and
/// is completed by the locale the turn was served in, the conversation it belongs to and the
/// id the turn was answered under: the bot and the alias are the DESTINATION's, since audio
/// logging is configured on one alias, and the request id is what a client holding a
/// response correlates the audio of its own turn by.
fn object_key(destination: &AudioDestination, key: &SessionKey, request_id: &str) -> String {
    let object = format!(
        "{}/{}/{request_id}.{WAVE_SUFFIX}",
        key.locale_id, key.session_id
    );
    let prefix = destination.log_prefix.trim_matches('/');
    if prefix.is_empty() {
        return object;
    }
    format!("{prefix}/{object}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bucket is the resource field of the configured ARN, and a value that is no
    /// Amazon S3 bucket ARN names no destination at all.
    #[test]
    fn a_destination_is_the_bucket_its_arn_names() {
        // (case, the configured `s3BucketArn`, the bucket it names)
        let rows: [(&str, &str, Option<&str>); 6] = [
            ("a bucket ARN", "arn:aws:s3:::lex-audio", Some("lex-audio")),
            (
                "a bucket ARN with a key path",
                "arn:aws:s3:::lex-audio/turns",
                Some("lex-audio"),
            ),
            (
                "a bucket ARN with surrounding space",
                "  arn:aws:s3:::lex-audio  ",
                Some("lex-audio"),
            ),
            ("a bare bucket name", "lex-audio", None),
            (
                "another service's ARN",
                "arn:aws:logs:us-east-1:123456789012:log-group:lex",
                None,
            ),
            ("an ARN naming no bucket", "arn:aws:s3:::", None),
        ];
        for (case, arn, expected) in rows {
            let configured = lexmodels::ops::types::S3BucketLogDestination {
                kms_key_arn: None,
                s3_bucket_arn: arn.to_string(),
                log_prefix: "audio".to_string(),
            };
            let named = destination(&configured).map(|destination| destination.bucket);
            assert_eq!(
                named.as_deref(),
                expected,
                "case {case:?}: expected the destination bucket {expected:?}, got {named:?}"
            );
        }
    }

    /// The key begins with the configured prefix, carries the locale and the conversation,
    /// and ENDS with the id the turn was answered under — whatever the prefix was spelled
    /// like.
    #[test]
    fn a_key_is_the_prefix_the_conversation_and_the_answered_request() {
        // (case, the configured `logPrefix`, what the key begins with)
        let rows: [(&str, &str, &str); 4] = [
            ("a plain prefix", "audio", "audio/"),
            ("a nested prefix", "logs/audio", "logs/audio/"),
            ("a prefix with separators around it", "/audio/", "audio/"),
            ("no prefix at all", "", ""),
        ];
        let key = SessionKey::new("BOTID00001", "TSTALIASID", "en_US", "session-7");
        for (case, log_prefix, begins) in rows {
            let destination = AudioDestination {
                bucket: "lex-audio".to_string(),
                log_prefix: log_prefix.to_string(),
            };
            let object = object_key(&destination, &key, "11112222-3333-4444-5555-666677778888");
            assert_eq!(
                object,
                format!("{begins}en_US/session-7/11112222-3333-4444-5555-666677778888.wav"),
                "case {case:?}: expected a key under {begins:?} named for the answered \
                 request, got {object:?}"
            );
        }
    }

    /// The stored object is a RIFF/WAVE file of the samples the request carried, at the rate
    /// and channel count it declared — over every sample layout this service reads one out
    /// of, and nothing at all for a size it reads none out of.
    #[test]
    fn a_stored_object_is_a_wave_file_of_the_samples_the_request_carried() {
        /// The body of the first chunk of the RIFF/WAVE file `bytes` whose identifier is
        /// `id`, or `None` when the bytes are no RIFF/WAVE file or carry no such chunk —
        /// the walk a reader of the bucket makes.
        fn chunk<'a>(bytes: &'a [u8], id: &[u8; 4]) -> Option<&'a [u8]> {
            if bytes.get(0..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
                return None;
            }
            let mut at = 12usize;
            while at + 8 <= bytes.len() {
                let header: [u8; 4] = bytes.get(at + 4..at + 8)?.try_into().ok()?;
                let length = usize::try_from(u32::from_le_bytes(header)).ok()?;
                let body = bytes.get(at + 8..at + 8 + length)?;
                if bytes.get(at..at + 4)? == id {
                    return Some(body);
                }
                at += 8 + length + (length % 2);
            }
            None
        }

        // (case, the layout the request declared, the samples it carried, the data chunk
        //  the stored file holds)
        //
        // The rows differ along what the layout generalises over: the sample size, the byte
        // order, the channel count and the rate. Factored into a `type` so the table's
        // shape has a name of its own.
        type Stored = (&'static str, LinearPcm, Vec<u8>, Option<Vec<u8>>);
        let little = LinearPcm {
            sample_rate: 16_000,
            sample_size_bits: 16,
            channel_count: 1,
            big_endian: false,
        };
        let rows: [Stored; 5] = [
            (
                "16-bit little-endian mono at 16 kHz",
                little,
                vec![0x01, 0x02, 0xff, 0x7f],
                Some(vec![0x01, 0x02, 0xff, 0x7f]),
            ),
            (
                "16-bit big-endian, stored in the order a WAVE file holds",
                LinearPcm {
                    big_endian: true,
                    ..little
                },
                vec![0x01, 0x02, 0x7f, 0xff],
                Some(vec![0x02, 0x01, 0xff, 0x7f]),
            ),
            (
                "two interleaved channels at 8 kHz",
                LinearPcm {
                    sample_rate: 8_000,
                    channel_count: 2,
                    ..little
                },
                vec![0x01, 0x02, 0x03, 0x04],
                Some(vec![0x01, 0x02, 0x03, 0x04]),
            ),
            (
                "8-bit samples, widened to the stored size",
                LinearPcm {
                    sample_size_bits: 8,
                    ..little
                },
                vec![0x00, 0x7f, 0x80],
                Some(vec![0x00, 0x00, 0x00, 0x7f, 0x00, 0x80]),
            ),
            (
                "a sample size no request is read at",
                LinearPcm {
                    sample_size_bits: 24,
                    ..little
                },
                vec![0x01, 0x02, 0x03],
                None,
            ),
        ];

        for (case, layout, audio, expected) in rows {
            let file = wave(layout, &audio);
            let Some(expected) = expected else {
                assert!(
                    file.is_none(),
                    "case {case:?}: expected no file at all, got {:?} byte(s)",
                    file.map(|file| file.len())
                );
                continue;
            };
            let file = file.unwrap_or_else(|| panic!("case {case:?}: expected a stored file"));
            let data = chunk(&file, b"data")
                .unwrap_or_else(|| panic!("case {case:?}: expected a RIFF/WAVE data chunk"));
            assert_eq!(
                data, expected,
                "case {case:?}: expected the samples the request carried, got {data:?}"
            );
            let format = chunk(&file, b"fmt ")
                .unwrap_or_else(|| panic!("case {case:?}: expected a RIFF/WAVE fmt chunk"));
            let channels = u16::from_le_bytes([format[2], format[3]]);
            let rate = u32::from_le_bytes([format[4], format[5], format[6], format[7]]);
            let bits = u16::from_le_bytes([format[14], format[15]]);
            assert_eq!(
                (channels, rate, bits),
                (layout.channel_count, layout.sample_rate, STORED_SAMPLE_BITS),
                "case {case:?}: expected the declared rate and channels, got \
                 {channels} channel(s) at {rate} Hz in {bits} bits"
            );
        }
    }
}
