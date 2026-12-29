// SPDX-License-Identifier: CC0-1.0

//! The SPEECH a job's media holds: the words read out of the stored audio, and the
//! transcript document a finished job serves for them.
//!
//! THE RULE: a transcription job's output document holds the speech of the media it
//! processed — `Transcript$TranscriptFileUri` is "The Amazon S3 location of your
//! transcript. You can use this URI to access or download your transcript"
//! (`smithy_query(query="doc", shape="Transcript", member="TranscriptFileUri")`, and
//! `MedicalTranscript$TranscriptFileUri` says the same of its own) — so a job that
//! completed over media carrying words serves those words, one item per token, rather than
//! an empty result.
//!
//! WHERE THE WORDS COME FROM: the stored object's own SAMPLES. The audio an emulated
//! workflow transcribes is audio this emulator SPOKE, and a stream of its speech carries
//! what it is saying in the least significant bit of each sample
//! ([`::service_common::spoken_audio`], which lays that frame out once for the service that
//! writes it and this one that reads it). The read here is therefore a read of the MEDIA:
//! the bytes fetched from the object store are decoded as the container declares them
//! ([`speech_in_media`]) and the frames in those samples are recovered and checked. Media
//! whose encoding keeps no samples to carry a frame — a Layer III stream, an Opus stream —
//! declares the same frame in its container's own METADATA instead, and that declaration is
//! read out of the media bytes alike ([`speech_in_media`]). Media carrying neither — a
//! recording made elsewhere, a container this service does not decode — yields no word,
//! which is a transcription that recovered nothing rather than an invented one.
//!
//! WHAT IS RECOVERED AND WHAT IS NOT: the words, their order and the stretch of audio each
//! is spoken over, because the samples carry exactly those. The punctuation is not
//! recovered — it is WRITTEN: a transcript is written text, so the end of an utterance is
//! the end of a sentence and is written with the mark that closes one
//! ([`SENTENCE_PUNCTUATION`]). No speaker is told apart, no
//! entity is identified and no word is redacted here; those are layers over this word
//! stream, and each belongs to the member of the request that asks for it.

/// How many samples of one media object are examined for speech.
///
/// CHOSEN to match the bounded prefix a job start already reads of a stored object
/// ([`super::MEDIA_HEADER_BYTES`]), which holds at most this many 16-bit samples: the work
/// and the memory one recovery costs are then fixed whether the media reached it as that
/// ranged read or as a blob carried in the request, and neither is decided by what a
/// container's own header DECLARES its length to be — only by the samples the bytes in
/// hand really hold. At 16 kHz it is about half a minute of speech.
pub const MAX_EXAMINED_SAMPLES: usize = (super::MEDIA_HEADER_BYTES / 2) as usize;

/// The speech the media bytes `bytes` carry, in the order the audio holds it — empty for
/// media carrying none.
///
/// `bytes` is the bounded prefix of the stored object the start already read
/// ([`super::MEDIA_HEADER_BYTES`]), so the words recovered are those spoken in that prefix
/// and the work one start does stays fixed however large the media is.
///
/// TWO PLACES ONE FRAME CAN RIDE, read in the order the audio settles them:
///
/// * the SAMPLES ([`speech_in_samples`]) — the frame the speaker wrote into them, which is
///   what a container storing the samples untouched carries;
/// * the container's own METADATA ([`::service_common::spoken_audio::speech_in_metadata`])
///   — the same frame written as text, which is how a stream whose encoding keeps no
///   samples carries what it says.
///
/// A declaration stands for ONE utterance of the stream it belongs to, beginning where the
/// speaker's own timeline does, because a container states its metadata for the stream
/// rather than at an offset in it.
pub fn speech_in_media(bytes: &[u8]) -> Vec<SpokenUtterance> {
    let sampled = speech_in_samples(bytes);
    if !sampled.is_empty() {
        return sampled;
    }
    ::service_common::spoken_audio::speech_in_metadata(bytes)
        .map(|speech| vec![SpokenUtterance::of(speech, 0)])
        .unwrap_or_default()
}

/// The speech the SAMPLES of `bytes` carry ([`speech_in_media`], which also reads what the
/// container declares).
///
/// Only LINEAR PCM samples carry a frame at all, so only the container that stores them
/// untouched is decoded: a RIFF/WAVE file of single-channel signed 16-bit samples, read
/// with the maintained `hound` decoder rather than by taking the chunks apart here. A
/// truncated prefix is read as far as it goes — each frame is self-delimiting, so the
/// utterances inside the prefix are recovered whole and a frame the prefix cut through is
/// refused by its own checksum.
///
/// What is read and held is bounded by the BYTES IN HAND and by
/// [`MAX_EXAMINED_SAMPLES`], never by the length the container declares for itself: a
/// header stating a data chunk of any size is a caller's claim about an object, so the
/// buffer is reserved for what could actually be decoded out of this slice and the decode
/// stops there.
fn speech_in_samples(bytes: &[u8]) -> Vec<SpokenUtterance> {
    let Ok(reader) = ::hound::WavReader::new(::std::io::Cursor::new(bytes)) else {
        return Vec::new();
    };
    let spec = reader.spec();
    if spec.channels != 1
        || spec.bits_per_sample != 16
        || spec.sample_format != ::hound::SampleFormat::Int
    {
        return Vec::new();
    }
    let examined = ::std::cmp::min(bytes.len() / 2, MAX_EXAMINED_SAMPLES);
    let mut samples: Vec<i16> = Vec::with_capacity(examined);
    samples.extend(
        reader
            .into_samples::<i16>()
            .take(examined)
            .map_while(::std::result::Result::ok),
    );
    ::service_common::spoken_audio::spoken_utterances(&samples, spec.sample_rate)
}

/// One utterance of the speech a job's media carries ([`::service_common::spoken_audio`]).
pub use ::service_common::spoken_audio::{SpokenUtterance, SpokenWord};

use super::{PiiRedaction, SpeakerPartition};

/// The punctuation mark a transcript closes a sentence with.
///
/// The speech recovered from the media is divided into UTTERANCES — stretches of speech the
/// audio itself bounds — and the end of one is the end of what was said, which a transcript
/// writes as a full stop. ONE home for the mark, so the document a finished job serves
/// ([`transcript_results`]), the captions written from the same speech
/// ([`subtitle_cues`]) and the result the synchronous operation answers
/// (`crate::ops::transcribe_audio`) all close a sentence alike.
pub const SENTENCE_PUNCTUATION: &str = ".";

/// The reading of one utterance as a transcript WRITES it: the words `spoken` in it,
/// separated by single spaces, closed with the mark that ends a sentence
/// ([`SENTENCE_PUNCTUATION`]).
pub fn sentence_reading(spoken: &[String]) -> String {
    format!("{}{SENTENCE_PUNCTUATION}", spoken.join(" "))
}

/// The text of `speech`: every word it carries, in audio order, separated by single
/// spaces — the WORD STREAM, without the marks a transcript closes its sentences with
/// ([`sentence_reading`], which is how the document writes the same speech).
pub fn transcript_text(speech: &[SpokenUtterance]) -> String {
    speech
        .iter()
        .flat_map(|utterance| utterance.words.iter().map(|word| word.text.as_str()))
        .collect::<Vec<&str>>()
        .join(" ")
}

/// The confidence an item is reported with.
///
/// The recovery is EXACT or it does not happen: a frame is accepted only once its own
/// checksum agrees with the samples it was read from ([`speech_in_media`]), so a word that
/// reached the transcript is the word that was spoken and nothing was guessed about it.
const ITEM_CONFIDENCE: &str = "1.0";

/// The `type` of an item standing for a spoken word, as a transcript document spells it
/// beside [`PUNCTUATION_ITEM`] (recorded behaviour: the document's schema is not modelled).
const PRONUNCIATION_ITEM: &str = "pronunciation";

/// The `type` of an item standing for a punctuation mark, beside [`PRONUNCIATION_ITEM`].
const PUNCTUATION_ITEM: &str = "punctuation";

/// The confidence a PUNCTUATION item is reported with.
///
/// A mark is written by the transcript rather than recovered from the audio
/// ([`SENTENCE_PUNCTUATION`]): no sound was recognised as it, so nothing about it was
/// recognised with confidence — unlike a word, which is reported with
/// [`ITEM_CONFIDENCE`].
const PUNCTUATION_CONFIDENCE: &str = "0.0";

/// How one job's transcript document is written: what the request asked the service to
/// report about the speech it recovered, and which of the two copies of it this is.
///
/// A job's own request decides each of these, and nothing about the speech does, which is
/// why they travel together rather than being read off the word stream: the language the
/// transcript is in, whether the speech is partitioned by speaker and into how many, and
/// whether this copy is the redacted one.
#[derive(Debug, Clone, Default)]
pub struct TranscriptRendering {
    /// The `LanguageCode` the finished job reports, which the document names as its own
    /// `language_code`; `None` for a job holding none.
    pub language_code: Option<String>,
    /// `ShowSpeakerLabels`: whether the request asked for the speech to be partitioned by
    /// speaker.
    pub show_speaker_labels: bool,
    /// `MaxSpeakerLabels`: how many speakers that partition may hold
    /// ([`SpeakerPartition::of`]).
    pub max_speaker_labels: Option<i32>,
    /// The redaction this copy of the transcript is written with
    /// ([`PiiRedaction`]); `None` for the unredacted copy.
    pub redaction: Option<PiiRedaction>,
}

impl TranscriptRendering {
    /// `token` as this copy of the transcript writes it: redacted where this is the
    /// redacted copy and the token evidences an entity it takes out, and the token itself
    /// otherwise.
    fn written(&self, token: &str) -> String {
        match self.redaction.as_ref() {
            Some(redaction) => redaction.written(token),
            None => token.to_string(),
        }
    }
}

/// The `results` of the transcript document a finished job serves over `speech`, written
/// as `rendering` asks.
///
/// Three members, every one of them PRESENT whether or not a word was recovered, so a
/// client that walks one finds a list it can read to its end:
///
/// * `transcripts` — the one transcript of the job, holding the whole spoken text: each
///   utterance read as the sentence it is, closed with the mark that ends a sentence
///   ([`sentence_reading`]);
/// * `items` — one entry per token, in audio order. A TOKEN is a word or a punctuation
///   mark: a word carries its content and the stretch of audio it is spoken over, in
///   seconds from the start of the media, which is what the samples it was read out of say
///   about it; the mark that closes an utterance is an item of its own
///   ([`PUNCTUATION_ITEM`]) carrying no times, since no stretch of audio is spoken for a
///   punctuation mark;
/// * `audio_segments` — the segmentation over those items: one segment per UTTERANCE in the
///   media, carrying its own text, its stretch and the ids of the items inside it — its
///   closing mark included — so a recording spliced together from several utterances
///   reports them as the segments they are.
///
/// A result of a job that reports a `LanguageCode` also names that language as its own
/// `language_code`, so a client reading the document knows which language it is reading
/// without holding the job record — whether the request named the language or the service
/// identified it.
///
/// A job that asked for speaker partitioning gains a fourth, `speaker_labels` — how many
/// speakers the media holds and which stretch each of them speaks
/// ([`SpeakerPartition`]) — and every item and segment of the speech carries the
/// `speaker_label` of the speaker it belongs to. A job that asked for none has nothing
/// partitioned and reports no such member.
pub fn transcript_results(
    speech: &[SpokenUtterance],
    rendering: &TranscriptRendering,
) -> ::serde_json::Value {
    let partition = rendering
        .show_speaker_labels
        .then(|| SpeakerPartition::of(speech, rendering.max_speaker_labels));
    let mut items = Vec::new();
    let mut segments = Vec::new();
    let mut speaker_segments = Vec::new();
    let mut sentences: Vec<String> = Vec::new();
    for (index, utterance) in speech.iter().enumerate() {
        let first = items.len();
        let speaker = partition
            .as_ref()
            .and_then(|partition| partition.label_of(index));
        let mut spoken: Vec<String> = Vec::new();
        let mut speaker_items = Vec::new();
        for word in &utterance.words {
            let content = rendering.written(&word.text);
            let mut item = ::serde_json::json!({
                "id": items.len(),
                "type": PRONUNCIATION_ITEM,
                "alternatives": [{"confidence": ITEM_CONFIDENCE, "content": content}],
                "start_time": seconds(word.start_ms),
                "end_time": seconds(word.end_ms),
            });
            if let (Some(speaker), Some(object)) = (speaker, item.as_object_mut()) {
                object.insert(
                    "speaker_label".to_string(),
                    ::serde_json::Value::String(speaker.to_string()),
                );
                speaker_items.push(::serde_json::json!({
                    "start_time": seconds(word.start_ms),
                    "end_time": seconds(word.end_ms),
                    "speaker_label": speaker,
                }));
            }
            spoken.push(content);
            items.push(item);
        }
        // The SENTENCE this utterance is, closed: an item is a word or a punctuation mark,
        // and the mark that ends the sentence is one item of its own. It is spoken over no
        // stretch of audio at all, so it carries no times — and it belongs to the speaker
        // who spoke the utterance, so it names that speaker wherever the items do.
        let reading = if spoken.is_empty() {
            String::new()
        } else {
            let mut mark = ::serde_json::json!({
                "id": items.len(),
                "type": PUNCTUATION_ITEM,
                "alternatives": [
                    {"confidence": PUNCTUATION_CONFIDENCE, "content": SENTENCE_PUNCTUATION},
                ],
            });
            if let (Some(speaker), Some(object)) = (speaker, mark.as_object_mut()) {
                object.insert(
                    "speaker_label".to_string(),
                    ::serde_json::Value::String(speaker.to_string()),
                );
            }
            items.push(mark);
            sentence_reading(&spoken)
        };
        let mut segment = ::serde_json::json!({
            "id": index,
            "transcript": &reading,
            "start_time": seconds(utterance.start_ms),
            "end_time": seconds(utterance.end_ms()),
            "items": (first..items.len()).collect::<Vec<usize>>(),
        });
        if let (Some(speaker), Some(object)) = (speaker, segment.as_object_mut()) {
            object.insert(
                "speaker_label".to_string(),
                ::serde_json::Value::String(speaker.to_string()),
            );
            speaker_segments.push(::serde_json::json!({
                "start_time": seconds(utterance.start_ms),
                "end_time": seconds(utterance.end_ms()),
                "speaker_label": speaker,
                "items": speaker_items,
            }));
        }
        if !reading.is_empty() {
            sentences.push(reading);
        }
        segments.push(segment);
    }
    let mut results = ::serde_json::json!({
        "transcripts": [{"transcript": sentences.join(" ")}],
        "items": items,
        "audio_segments": segments,
    });
    if let (Some(language_code), Some(object)) =
        (rendering.language_code.as_ref(), results.as_object_mut())
    {
        object.insert(
            "language_code".to_string(),
            ::serde_json::Value::String(language_code.clone()),
        );
    }
    if let (Some(partition), Some(object)) = (partition.as_ref(), results.as_object_mut()) {
        object.insert(
            "speaker_labels".to_string(),
            ::serde_json::json!({
                "speakers": partition.speakers(),
                "segments": speaker_segments,
            }),
        );
    }
    results
}

/// A millisecond instant of the media as a transcript document reports one: seconds, as a
/// string, at the millisecond resolution the samples were timed at.
fn seconds(milliseconds: u64) -> String {
    format!("{:.3}", milliseconds as f64 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A single-channel 16-bit RIFF/WAVE file of `samples` at `rate`, as a caller uploads
    /// one.
    fn wave(samples: &[i16], rate: u32) -> Vec<u8> {
        let spec = ::hound::WavSpec {
            channels: 1,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: ::hound::SampleFormat::Int,
        };
        let mut file = ::std::io::Cursor::new(Vec::new());
        {
            let mut writer = ::hound::WavWriter::new(&mut file, spec).expect("the writer opens");
            for sample in samples {
                writer.write_sample(*sample).expect("a sample is written");
            }
            writer.finalize().expect("the file is finalised");
        }
        file.into_inner()
    }

    /// The samples of a stream of `count` samples carrying `words`, as the speaking
    /// service emits one.
    fn spoken(words: &[&str], count: usize) -> Vec<i16> {
        let mut pcm: Vec<u8> = (0..count)
            .flat_map(|index| (((index as f32 * 0.05).sin() * 9_000.0) as i16).to_le_bytes())
            .collect();
        let spoken: Vec<SpokenWord> = words
            .iter()
            .enumerate()
            .map(|(index, text)| SpokenWord {
                text: (*text).to_string(),
                start_ms: index as u64 * 400,
                end_ms: index as u64 * 400 + 350,
            })
            .collect();
        assert!(
            ::service_common::spoken_audio::write_into_pcm16le(&mut pcm, &spoken),
            "the fixture stream has room for the words"
        );
        pcm.as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair))
            .collect()
    }

    /// RULE: the words of the media are the words of the transcript, and media carrying
    /// none transcribes to nothing.
    #[test]
    fn the_transcript_holds_the_words_the_media_carries() {
        let cases: Vec<(&str, Vec<&str>)> = vec![
            ("one word", vec!["metformin"]),
            (
                "a dictated sentence",
                vec![
                    "Patient",
                    "takes",
                    "metformin",
                    "500",
                    "milligrams",
                    "twice",
                    "daily",
                ],
            ),
            ("no speech", vec![]),
        ];
        for (case, words) in cases {
            let samples = if words.is_empty() {
                (0..60_000)
                    .map(|index| ((index as f32 * 0.05).sin() * 9_000.0) as i16)
                    .collect()
            } else {
                spoken(&words, 60_000)
            };
            let recovered = speech_in_media(&wave(&samples, 16_000));
            let text = transcript_text(&recovered);
            assert_eq!(
                text,
                words.join(" "),
                "case {case:?}: expected the spoken words, got {text:?}"
            );
            let results = transcript_results(&recovered, &TranscriptRendering::default());
            // The document reads the utterance as the SENTENCE it is: the words, closed
            // with the mark a transcript ends a sentence with. Media carrying no word is
            // no sentence, so it closes with nothing.
            let reading = if words.is_empty() {
                String::new()
            } else {
                format!("{text}{SENTENCE_PUNCTUATION}")
            };
            assert_eq!(
                results["transcripts"][0]["transcript"].as_str(),
                Some(reading.as_str()),
                "case {case:?}: the document reads the speech as a sentence, got {results}"
            );
            let items = results["items"].as_array().expect("items is a list");
            assert_eq!(
                items.len(),
                words.len() + usize::from(!words.is_empty()),
                "case {case:?}: expected one item a word and one for the closing mark, \
                 got {items:?}"
            );
            if let Some(mark) = items.last().filter(|_| !words.is_empty()) {
                assert_eq!(
                    (
                        mark["type"].as_str(),
                        mark["alternatives"][0]["content"].as_str(),
                        mark.get("start_time"),
                        mark.get("end_time"),
                    ),
                    (
                        Some(PUNCTUATION_ITEM),
                        Some(SENTENCE_PUNCTUATION),
                        None,
                        None
                    ),
                    "case {case:?}: the sentence closes with an untimed punctuation item, \
                     got {mark}"
                );
            }
            for (item, word) in items.iter().zip(&words) {
                assert_eq!(
                    item["alternatives"][0]["content"].as_str(),
                    Some(*word),
                    "case {case:?}: expected the item to carry {word:?}, got {item}"
                );
                assert_eq!(
                    item["type"].as_str(),
                    Some(PRONUNCIATION_ITEM),
                    "case {case:?}: a spoken word is a pronunciation item, got {item}"
                );
            }
        }
    }

    /// RULE: the item times are the stretch of audio each word is spoken over, and the
    /// segments cover the items they hold.
    #[test]
    fn the_items_are_timed_by_the_audio_they_were_read_from() {
        let samples = spoken(&["Patient", "takes", "metformin"], 60_000);
        let recovered = speech_in_media(&wave(&samples, 16_000));
        let results = transcript_results(&recovered, &TranscriptRendering::default());
        let items = results["items"].as_array().expect("items is a list");
        // The WORDS are what the audio timed; the mark closing the sentence is spoken over
        // no stretch of it, so it is not among them.
        let spoken_items: Vec<&::serde_json::Value> = items
            .iter()
            .filter(|item| item["type"].as_str() == Some(PRONUNCIATION_ITEM))
            .collect();
        for (index, item) in spoken_items.iter().enumerate() {
            let start = item["start_time"]
                .as_str()
                .and_then(|value| value.parse::<f64>().ok())
                .expect("a pronunciation item is timed");
            let end = item["end_time"]
                .as_str()
                .and_then(|value| value.parse::<f64>().ok())
                .expect("a pronunciation item is timed");
            assert!(
                end > start,
                "item {index}: expected a stretch of audio, got {start} to {end}"
            );
            assert!(
                (start - index as f64 * 0.4).abs() < 1e-6,
                "item {index}: expected it 0.4 s apart, got {start}"
            );
        }
        let segments = results["audio_segments"]
            .as_array()
            .expect("audio_segments is a list");
        assert_eq!(
            spoken_items.len(),
            3,
            "every spoken word is a timed item, got {items:?}"
        );
        assert_eq!(
            segments.len(),
            1,
            "one utterance is one segment, got {segments:?}"
        );
        assert_eq!(
            segments[0]["items"].as_array().map(Vec::len),
            Some(items.len()),
            "the segment holds every item of its utterance, got {}",
            segments[0]
        );
    }

    /// RULE: only a container that keeps the samples carries words, and nothing else is
    /// read as speech.
    #[test]
    fn media_that_keeps_no_samples_carries_no_word() {
        let samples = spoken(&["metformin", "twice", "daily"], 60_000);
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("not a container at all", b"not audio at all".to_vec()),
            ("an empty object", Vec::new()),
            (
                "a stereo file, whose samples are two streams",
                {
                    let spec = ::hound::WavSpec {
                        channels: 2,
                        sample_rate: 16_000,
                        bits_per_sample: 16,
                        sample_format: ::hound::SampleFormat::Int,
                    };
                    let mut file = ::std::io::Cursor::new(Vec::new());
                    {
                        let mut writer =
                            ::hound::WavWriter::new(&mut file, spec).expect("the writer opens");
                        for sample in &samples {
                            writer.write_sample(*sample).expect("left");
                            writer.write_sample(*sample).expect("right");
                        }
                        writer.finalize().expect("finalised");
                    }
                    file.into_inner()
                },
            ),
        ];
        for (case, bytes) in cases {
            let recovered = speech_in_media(&bytes);
            assert!(
                recovered.is_empty(),
                "case {case:?}: expected no speech, got {recovered:?}"
            );
        }
        // The same samples in the container that does keep them DO carry the words, so the
        // cases above fail for what they are and not because nothing was written.
        assert_eq!(
            transcript_text(&speech_in_media(&wave(&samples, 16_000))),
            "metformin twice daily",
            "the single-channel file carries the words"
        );
    }

    /// RULE: media whose encoding keeps no samples to carry a frame declares the same
    /// speech in its container's own metadata, and the words recovered from the media are
    /// the words it declares.
    ///
    /// The rows differ along what the rule generalises over: how many words the stream
    /// says, where in the container the declaration sits, and a container that declares
    /// nothing.
    #[test]
    fn media_declaring_its_speech_carries_the_words_it_declares() {
        /// A stream whose samples carry nothing a frame could ride in: four bytes of MPEG
        /// frame header and silent main data, with `declared` in the tag ahead of it where
        /// the row has one.
        fn stream(declared: Option<&str>, trailing: bool) -> Vec<u8> {
            let tag: Vec<u8> = declared
                .map(|declared| {
                    let mut tag = b"ID3\x04\x00\x00\x00\x00\x01\x00TXXX\x03SPOKEN\x00".to_vec();
                    tag.extend_from_slice(declared.as_bytes());
                    tag
                })
                .unwrap_or_default();
            let mut frames = vec![0xFF, 0xFB, 0x90, 0xC0];
            frames.resize(frames.len() + 400, 0);
            if trailing {
                // The declaration behind the audio rather than ahead of it: a reader finds
                // it by its own marker wherever the container put it.
                let mut out = frames;
                out.extend_from_slice(&tag);
                return out;
            }
            let mut out = tag;
            out.extend_from_slice(&frames);
            out
        }

        let rows: Vec<(&str, Vec<&str>, bool)> = vec![
            ("one word", vec!["Please"], false),
            (
                "a dictated sentence",
                vec!["Please", "send", "12", "boxes", "today"],
                false,
            ),
            (
                "a declaration behind the audio",
                vec!["Thank", "you"],
                true,
            ),
        ];
        for (case, texts, trailing) in rows {
            let speech = ::service_common::spoken_audio::SpokenSpeech {
                language: Some("en-US".to_string()),
                voice: Some("Joanna".to_string()),
                words: texts
                    .iter()
                    .enumerate()
                    .map(|(index, text)| SpokenWord {
                        text: (*text).to_string(),
                        start_ms: index as u64 * 400,
                        end_ms: index as u64 * 400 + 350,
                    })
                    .collect(),
            };
            let declared = ::service_common::spoken_audio::speech_metadata(&speech)
                .unwrap_or_else(|| panic!("case {case:?}: speech with words is declarable"));
            let recovered = speech_in_media(&stream(Some(&declared), trailing));
            let text = transcript_text(&recovered);
            assert_eq!(
                text,
                texts.join(" "),
                "case {case:?}: expected the declared words, got {text:?}"
            );
            assert_eq!(
                recovered.len(),
                1,
                "case {case:?}: a declaration stands for one utterance, got {recovered:?}"
            );
            assert_eq!(
                recovered[0].language.as_deref(),
                Some("en-US"),
                "case {case:?}: the declaration carries the language it is spoken in, got \
                 {recovered:?}"
            );
            // The same container declaring nothing carries no word, so the rows above
            // recover what the stream DECLARES and not what its framing is.
            let silent = speech_in_media(&stream(None, trailing));
            assert!(
                silent.is_empty(),
                "case {case:?}: a stream declaring nothing carries no word, got {silent:?}"
            );
        }
    }

    /// RULE: a container's own DECLARATION of its length is a claim about an object, not a
    /// measurement of it: what is read, and what is held while reading, comes from the
    /// bytes in hand ([`MAX_EXAMINED_SAMPLES`]), so a file declaring a stream of gigabytes
    /// nobody uploaded yields the words of the samples that are there — and no word, and
    /// nothing sized from the declaration, where there are none.
    #[test]
    fn a_declared_length_decides_neither_what_is_read_nor_what_is_held() {
        let spoken_samples = spoken(&["metformin", "twice", "daily"], 60_000);
        // A length of gigabytes, written over the length the data chunk declares for
        // itself — the four bytes behind its own `data` tag. Even, so it is a whole number
        // of this file's own two-byte samples and the claim is one the container could
        // make.
        let huge = (u32::MAX - 1).to_le_bytes();
        let declaring_gigabytes = |mut file: Vec<u8>| {
            let data_at = file
                .windows(4)
                .position(|window| window == b"data")
                .expect("the fixture carries a data chunk");
            file[data_at + 4..data_at + 8].copy_from_slice(&huge);
            file
        };
        for (case, file, expected) in [
            (
                "a file of real speech declaring gigabytes of it",
                declaring_gigabytes(wave(&spoken_samples, 16_000)),
                "metformin twice daily",
            ),
            (
                "a file of no samples at all declaring gigabytes of them",
                declaring_gigabytes(wave(&[], 16_000)),
                "",
            ),
        ] {
            // Whatever the declaration says, the read is of this slice: it answers with
            // the words of the samples the slice holds, and never with a stream the
            // declaration promised.
            let words = transcript_text(&speech_in_media(&file));
            assert_eq!(
                words, expected,
                "case {case:?}: expected the words the bytes in hand carry, got {words:?}"
            );
        }
        // The same file with the length it really has carries its words, so the rows above
        // are read for what their bytes hold rather than failing for how they were built.
        assert_eq!(
            transcript_text(&speech_in_media(&wave(&spoken_samples, 16_000))),
            "metformin twice daily",
            "a file that declares the stream it holds carries its words"
        );
    }
}
