// SPDX-License-Identifier: CC0-1.0

//! The WORDS a stream of this emulator's own speech carries, written into the stream
//! itself and read back out of it.
//!
//! This emulator SPEAKS: a text-to-speech service renders an utterance into samples from
//! the phonemes of the text it was handed. Another service LISTENS: a transcription
//! reports the words of the media it was pointed at. The two meet in the AUDIO and nowhere
//! else — the listener holds no name, id, request or state of the speaker's, and the media
//! reaches it as bytes somebody uploaded into an object store, possibly cut up and spliced
//! together on the way.
//!
//! So the speaker writes what it is saying into the samples it emits: one bit per sample,
//! in the LEAST SIGNIFICANT BIT of each signed 16-bit sample. That is a change of one part
//! in 32768 — below the quantisation step of the sample itself, so the waveform the
//! synthesiser computed is heard exactly as it was computed — and it rides in the samples
//! rather than beside them, so it survives everything that keeps the samples: a prefix cut
//! out of the stream, a RIFF/WAVE header wrapped around it, two utterances spliced into
//! one file.
//!
//! The listener reads those bits back out of the samples of the media it fetched, so the
//! words it reports are a function of the AUDIO it was given and of nothing else. Media
//! that carries no such stream — a recording made elsewhere, a lossy encoding that did not
//! keep the samples — yields no word at all, which is a transcription holding nothing
//! rather than an invented one.
//!
//! A frame is self-delimiting and self-checking: a sync word, the payload's length, a
//! CRC-32 of the payload, then the payload. The reader SCANS for a sync word at every
//! sample offset and accepts a frame only once its CRC agrees, so a stream spliced from
//! several utterances yields one frame per utterance — in the order the audio holds
//! them — and a stretch of audio that merely happens to spell a sync word yields nothing.
//!
//! WHERE THE SAMPLES ARE NOT KEPT: an encoding that does not carry the samples themselves
//! cannot carry bits written into them — a Layer III frame or an Opus packet is not the
//! samples it stands for, so a frame written into those samples would not survive its own
//! encoder. Such a stream carries the SAME frame in the one other part of the media both
//! ends share: the container's own metadata, written as text ([`speech_metadata`]) and read
//! back out of the media bytes ([`speech_in_metadata`]). It is still the AUDIO that carries
//! the words — a listener holds the media and nothing else — and media carrying neither
//! form yields no word at all.
//!
//! WHAT ELSE A FRAME CARRIES: the words are what is said, and two properties of the SPEECH
//! itself ride beside them, because they are properties of the audio rather than of either
//! service's records — the LANGUAGE the utterance is spoken in and WHICH VOICE speaks it
//! ([`SpokenSpeech`]). A listener reads both out of the samples: the language of a
//! recording is what identifying its language answers, and a recording spliced from two
//! voices is two speakers however it was assembled. Media that declares neither is media
//! whose speech says nothing about them, and a reader then knows nothing about them rather
//! than assuming.

/// One spoken WORD of an utterance: the word, and when it is spoken.
///
/// The times are milliseconds from the start of the utterance the word belongs to, which
/// is what a speaker's own timeline measures them in; a reader shifts them by where in the
/// media that utterance begins ([`spoken_utterances`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpokenWord {
    /// The word, as the text it is spoken from spells it.
    pub text: String,
    /// When the word begins, in milliseconds.
    pub start_ms: u64,
    /// When it ends, in milliseconds.
    pub end_ms: u64,
}

/// One UTTERANCE recovered from a stream: the words of one stretch of speech, with their
/// times measured from the start of the whole stream.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpokenUtterance {
    /// When this utterance begins in the stream, in milliseconds.
    pub start_ms: u64,
    /// The language this utterance is spoken in, as the speaker declared it
    /// ([`SpokenSpeech::language`]); `None` for speech that declared none.
    pub language: Option<String>,
    /// Which voice speaks it ([`SpokenSpeech::voice`]); `None` for speech that declared
    /// none.
    pub voice: Option<String>,
    /// Its words, in the order they are spoken, timed from the start of the stream.
    pub words: Vec<SpokenWord>,
}

/// The SPEECH one utterance carries, as the speaker writes it into its samples: what is
/// said, in which language, by which voice.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpokenSpeech {
    /// The language the utterance is spoken in, spelled as the speaker spells a language
    /// (`de-DE`); `None` where the speaker states none.
    pub language: Option<String>,
    /// Which voice speaks it, spelled as the speaker names its voices; `None` where the
    /// speaker states none. Two utterances naming different voices are two speakers,
    /// whichever stream they were spliced into.
    pub voice: Option<String>,
    /// The words, in the order they are spoken, timed from the start of the utterance.
    pub words: Vec<SpokenWord>,
}

impl SpokenSpeech {
    /// Speech that is `words` and declares nothing else about itself.
    #[must_use]
    pub fn of(words: &[SpokenWord]) -> Self {
        Self {
            language: None,
            voice: None,
            words: words.to_vec(),
        }
    }
}

impl SpokenUtterance {
    /// When the last word of this utterance ends, in milliseconds — the utterance's own
    /// start for one holding no word.
    pub fn end_ms(&self) -> u64 {
        self.words
            .iter()
            .map(|word| word.end_ms)
            .max()
            .unwrap_or(self.start_ms)
    }

    /// The utterance `speech` is when the stream holds it `at_ms` milliseconds in: its own
    /// declarations, and its words shifted from the speaker's own timeline onto the
    /// stream's.
    ///
    /// Saturating, because the shift is a sum of two values a caller's media supplied one
    /// of ([`MAX_WORD_MS`] bounds the other).
    #[must_use]
    pub fn of(speech: SpokenSpeech, at_ms: u64) -> Self {
        Self {
            start_ms: at_ms,
            language: speech.language,
            voice: speech.voice,
            words: speech
                .words
                .into_iter()
                .map(|word| SpokenWord {
                    text: word.text,
                    start_ms: word.start_ms.saturating_add(at_ms),
                    end_ms: word.end_ms.saturating_add(at_ms),
                })
                .collect(),
        }
    }
}

/// The sync word a frame opens with: eight bytes, so a run of audio spelling one by
/// chance is already unlikely before the CRC is checked.
const SYNC: [u8; 8] = [0xa7, b'S', b'P', b'O', b'K', b'E', b'N', b'1'];

/// The most payload bytes one frame may carry.
///
/// CHOSEN: it bounds what a reader materialises for ONE frame of a caller-supplied stream,
/// whatever the bits of that stream spell. Three minutes of speech is a few thousand
/// words, so this is room to spare for one utterance's own payload. What bounds the whole
/// SCAN is a different thing and is not this: a candidate the reader rejects advances the
/// scan past the bits it was read from ([`spoken_utterances`]), so every sample of a
/// stream is examined a fixed number of times however many candidates it spells.
pub const MAX_PAYLOAD_BYTES: usize = 64 * 1024;

/// The largest time a frame may place a word at, in milliseconds: a day of audio.
///
/// CHOSEN as the bound of what could be a time at all rather than as a feature — the times
/// come out of caller-supplied media, and no recording this emulator transcribes is a day
/// long. A frame carrying one outside it is refused WHOLE ([`payload_words`]) rather than
/// half-read, which is also what keeps every arithmetic on a word's times inside its own
/// type.
pub const MAX_WORD_MS: u64 = 24 * 60 * 60 * 1000;

/// How many bytes of header sit between the sync word and the payload: the payload's
/// length and its CRC-32, four bytes each, most significant byte first.
const HEADER_BYTES: usize = 8;

/// The frame carrying `words` and nothing else about the speech ([`speech_frame`]).
#[must_use]
pub fn frame(words: &[SpokenWord]) -> Vec<u8> {
    speech_frame(&SpokenSpeech::of(words))
}

/// The frame carrying `speech`: the sync word, the payload's length, its CRC-32 and the
/// payload itself.
///
/// Public so a speaker can ask how long its frame is before it decides whether the stream
/// it is about to write has room for one ([`write_speech_into_pcm16le`] answers that
/// itself).
#[must_use]
pub fn speech_frame(speech: &SpokenSpeech) -> Vec<u8> {
    let payload = payload_bytes(speech);
    let mut out = Vec::with_capacity(SYNC.len() + HEADER_BYTES + payload.len());
    out.extend_from_slice(&SYNC);
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(&crc32(&payload).to_be_bytes());
    out.extend_from_slice(&payload);
    out
}

/// The payload: the words with their times, and what the speech declares about itself, as
/// JSON — one maintained encoder for a structure two services read and write, rather than
/// a layout spelled twice. A property the speech states nothing about is left OUT of the
/// payload rather than written as a null, so a frame says only what its speaker knew.
fn payload_bytes(speech: &SpokenSpeech) -> Vec<u8> {
    let entries: Vec<::serde_json::Value> = speech
        .words
        .iter()
        .map(|word| {
            ::serde_json::json!({"w": word.text, "s": word.start_ms, "e": word.end_ms})
        })
        .collect();
    let mut payload = ::serde_json::Map::new();
    payload.insert("w".to_string(), ::serde_json::Value::Array(entries));
    for (key, value) in [("l", speech.language.as_ref()), ("v", speech.voice.as_ref())] {
        if let Some(value) = value {
            payload.insert(key.to_string(), ::serde_json::Value::String(value.clone()));
        }
    }
    ::serde_json::Value::Object(payload).to_string().into_bytes()
}

/// The speech a payload carries, or `None` for bytes that are not one — a payload that is
/// not the structure, and one whose times are not times (a word that ends before it
/// begins, or one placed past [`MAX_WORD_MS`]).
fn payload_speech(payload: &[u8]) -> Option<SpokenSpeech> {
    let document: ::serde_json::Value = ::serde_json::from_slice(payload).ok()?;
    let entries = document.get("w")?.as_array()?;
    let mut words = Vec::with_capacity(entries.len());
    for entry in entries {
        let text = entry.get("w")?.as_str()?.to_string();
        let start_ms = entry.get("s")?.as_u64()?;
        let end_ms = entry.get("e")?.as_u64()?;
        if end_ms < start_ms || end_ms > MAX_WORD_MS {
            return None;
        }
        words.push(SpokenWord {
            text,
            start_ms,
            end_ms,
        });
    }
    // A property the payload does not state is one the speech says nothing about; one
    // stated as anything but text is a payload that is not the structure.
    let stated = |key: &str| match document.get(key) {
        None => Some(None),
        Some(value) => value.as_str().map(|text| Some(text.to_string())),
    };
    Some(SpokenSpeech {
        language: stated("l")?,
        voice: stated("v")?,
        words,
    })
}

/// The CRC-32 of `payload`, from the maintained implementation of that checksum.
fn crc32(payload: &[u8]) -> u32 {
    let mut hasher = ::crc32fast::Hasher::new();
    hasher.update(payload);
    hasher.finalize()
}

/// Write `words` into the least significant bits of the signed 16-bit little-endian
/// samples in `pcm`, and report whether they were written.
///
/// Nothing is written for an utterance with no word in it (there is nothing to say), nor
/// into a stream with fewer samples than the frame has bits: a partial frame is one no
/// reader would accept, so the samples are left exactly as the synthesiser computed them.
/// Every other sample keeps its own value to within its last bit.
pub fn write_into_pcm16le(pcm: &mut [u8], words: &[SpokenWord]) -> bool {
    write_speech_into_pcm16le(pcm, &SpokenSpeech::of(words))
}

/// Write `speech` — its words and what it declares about itself — into the least
/// significant bits of the signed 16-bit little-endian samples in `pcm`, and report
/// whether it was written ([`write_into_pcm16le`], which writes the words alone).
pub fn write_speech_into_pcm16le(pcm: &mut [u8], speech: &SpokenSpeech) -> bool {
    if speech.words.is_empty() {
        return false;
    }
    let frame = speech_frame(speech);
    if frame.len() - SYNC.len() - HEADER_BYTES > MAX_PAYLOAD_BYTES || pcm.len() / 2 < frame.len() * 8
    {
        return false;
    }
    for (index, bit) in frame
        .iter()
        .flat_map(|byte| (0..8).rev().map(move |shift| (byte >> shift) & 1))
        .enumerate()
    {
        // The low byte of a little-endian sample is the first of its two, so the sample's
        // own least significant bit is bit 0 of the even-indexed byte.
        let byte = &mut pcm[index * 2];
        *byte = (*byte & !1) | bit;
    }
    true
}

/// What the WRITTEN form of a frame opens with, so a reader finds it in the metadata of a
/// container whatever else that container carries ([`speech_metadata`]).
pub const SPEECH_METADATA_MARKER: &str = "SPOKEN1:";

/// How many bytes of base64 one written frame may run to: the largest frame a reader
/// accepts, encoded. What bounds the DECODE of a caller-supplied stream, so a run of text
/// longer than this is not a frame however it is spelled.
const MAX_METADATA_BYTES: usize = (SYNC.len() + HEADER_BYTES + MAX_PAYLOAD_BYTES) / 3 * 4 + 4;

/// How many places in one stream are examined for a written frame.
///
/// CHOSEN: a container states its metadata once, so the first marker in a stream is the
/// one that carries it; the few behind it are examined so that text a caller put in
/// another field cannot hide the real declaration, and the scan stops there whatever the
/// bytes spell.
const MAX_METADATA_CANDIDATES: usize = 8;

/// `speech` as a container's own METADATA carries it: the marker, then the frame
/// ([`speech_frame`]) in standard base64 — and `None` for speech with no word in it (there
/// is nothing to say) or a frame larger than a reader accepts.
///
/// Text, because a container's metadata is text: an ID3v2 user-text frame and a Vorbis
/// comment each carry a string, and this is the string they carry. What it holds is the
/// same self-checking frame the samples of a stream carry, so a reader judges the two
/// alike (see this module's header for why a stream needs the written form at all).
#[must_use]
pub fn speech_metadata(speech: &SpokenSpeech) -> Option<String> {
    use ::base64::Engine as _;

    if speech.words.is_empty() {
        return None;
    }
    let frame = speech_frame(speech);
    if frame.len() - SYNC.len() - HEADER_BYTES > MAX_PAYLOAD_BYTES {
        return None;
    }
    Some(format!(
        "{SPEECH_METADATA_MARKER}{}",
        ::base64::engine::general_purpose::STANDARD.encode(&frame)
    ))
}

/// The speech the media `bytes` DECLARES in its own metadata ([`speech_metadata`]), or
/// `None` for media declaring none.
///
/// The bytes are a caller's media, so every marker in them is a candidate a reader has to
/// consider and each one is judged exactly as a frame read out of samples is: a length past
/// [`MAX_PAYLOAD_BYTES`], a checksum that disagrees or a payload that is not the structure
/// is not a frame. The work and the memory are bounded by [`MAX_METADATA_CANDIDATES`] and
/// [`MAX_METADATA_BYTES`] whatever the stream holds.
#[must_use]
pub fn speech_in_metadata(bytes: &[u8]) -> Option<SpokenSpeech> {
    let marker = SPEECH_METADATA_MARKER.as_bytes();
    let mut from = 0usize;
    for _ in 0..MAX_METADATA_CANDIDATES {
        let offset = bytes
            .get(from..)?
            .windows(marker.len())
            .position(|window| window == marker)?;
        let at = from + offset + marker.len();
        from = at;
        let run = bytes.get(at..bytes.len().min(at + MAX_METADATA_BYTES))?;
        let encoded = match run.iter().position(|byte| !is_base64_byte(*byte)) {
            Some(end) => &run[..end],
            None => run,
        };
        let Some(frame) = declared_frame(encoded) else {
            continue;
        };
        if let Some(speech) = frame_speech(&frame) {
            return Some(speech);
        }
    }
    None
}

/// How many base64 characters carry the fixed HEAD of a frame — its sync word, the
/// payload's length and the payload's checksum — which is what says how long the whole
/// declaration is.
const FRAME_HEAD_CHARS: usize = (SYNC.len() + HEADER_BYTES).div_ceil(3) * 4;

/// The frame the base64 run `encoded` OPENS with, or `None` for a run that opens with
/// none.
///
/// The run is read out of a caller's media, so what follows the declaration is whatever
/// the container holds next — and base64 spells the letters a container's own framing is
/// written in too. The frame's own head therefore decides how much of the run belongs to
/// it: its declared payload length (bounded by [`MAX_PAYLOAD_BYTES`]) says how many
/// characters the whole frame occupies, and only those are decoded.
fn declared_frame(encoded: &[u8]) -> Option<Vec<u8>> {
    use ::base64::Engine as _;

    let head = ::base64::engine::general_purpose::STANDARD
        .decode(encoded.get(..FRAME_HEAD_CHARS)?)
        .ok()?;
    let declared: [u8; 4] = head.get(SYNC.len()..SYNC.len() + 4)?.try_into().ok()?;
    let length = u32::from_be_bytes(declared) as usize;
    if length > MAX_PAYLOAD_BYTES {
        return None;
    }
    let characters = (SYNC.len() + HEADER_BYTES + length).div_ceil(3) * 4;
    ::base64::engine::general_purpose::STANDARD
        .decode(encoded.get(..characters)?)
        .ok()
}

/// Whether `byte` is one standard base64 spells an encoded frame with, so the run a
/// declaration occupies ends where the metadata around it begins.
fn is_base64_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'/' || byte == b'='
}

/// The speech the bytes of one frame carry, or `None` for bytes that are not a frame — one
/// opening with something else, one whose length does not match the payload behind it, one
/// whose checksum disagrees, and one whose payload is not the structure.
fn frame_speech(frame: &[u8]) -> Option<SpokenSpeech> {
    let rest = frame.strip_prefix(&SYNC)?;
    let (header, payload) = rest.split_at_checked(HEADER_BYTES)?;
    let [size_0, size_1, size_2, size_3, crc_0, crc_1, crc_2, crc_3] = header[..] else {
        return None;
    };
    let length = u32::from_be_bytes([size_0, size_1, size_2, size_3]) as usize;
    if length > MAX_PAYLOAD_BYTES || payload.len() != length {
        return None;
    }
    if crc32(payload) != u32::from_be_bytes([crc_0, crc_1, crc_2, crc_3]) {
        return None;
    }
    payload_speech(payload)
}

/// The utterances the samples of `samples` carry, in the order the stream holds them —
/// empty for audio carrying none.
///
/// `sample_rate` is the rate the stream's own container declares, which is what turns
/// where a frame sits in the stream into when its utterance is spoken.
///
/// BOUNDED BY THE STREAM'S OWN LENGTH, whatever the bits of it spell. The samples are a
/// caller's media, so every candidate sync word in them is a candidate a reader has to
/// consider — and each one's bits are examined ONCE: the scan advances past the header it
/// read and past the payload it read before it judges either, so a candidate that is not a
/// frame (a length past [`MAX_PAYLOAD_BYTES`], a payload the stream is too short for, a
/// checksum that disagrees, a payload that is not the structure) cannot make the samples
/// behind it be read again. The work is therefore a fixed multiple of the sample count
/// rather than that count times a frame's own ceiling, and the only allocation per
/// candidate is the payload it declared, itself capped.
///
/// One consequence worth stating: a stretch of audio that spells a sync word by chance
/// (one offset in 2^64) and then a plausible length is skipped past rather than
/// re-examined, so a frame that began inside that stretch is not recovered. A reader that
/// recovers no words reports none, which is what audio carrying none reports anyway.
#[must_use]
pub fn spoken_utterances(samples: &[i16], sample_rate: u32) -> Vec<SpokenUtterance> {
    let rate = u64::from(sample_rate.max(1));
    let mut found = Vec::new();
    let mut at = 0usize;
    // The scan reads a sync word at EVERY offset: a spliced stream begins its second
    // utterance wherever the first one ended, which is no particular multiple of anything.
    while let Some(start) = next_frame_start(samples, at) {
        at = start + SYNC.len() * 8;
        let Some(header) = bits_as_bytes(samples, at, HEADER_BYTES) else {
            break;
        };
        // The frame's own header: the payload's length and its CRC-32, four bytes each,
        // most significant byte first. Read as the eight bytes it is, so a header the
        // stream is too short for cannot be read as one.
        let [size_0, size_1, size_2, size_3, crc_0, crc_1, crc_2, crc_3] = header[..] else {
            break;
        };
        let length = u32::from_be_bytes([size_0, size_1, size_2, size_3]) as usize;
        let declared = u32::from_be_bytes([crc_0, crc_1, crc_2, crc_3]);
        // Past the header, before anything is judged by it: the bits it was read from are
        // examined, so the scan is past them whether or not a frame follows.
        at += HEADER_BYTES * 8;
        if length > MAX_PAYLOAD_BYTES {
            continue;
        }
        let Some(payload) = bits_as_bytes(samples, at, length) else {
            continue;
        };
        // ... and past the payload, for the same reason: reading it is what the samples it
        // was read from pay for.
        at += length * 8;
        if crc32(&payload) != declared {
            continue;
        }
        let Some(speech) = payload_speech(&payload) else {
            continue;
        };
        // Where the frame sits in the stream is when its utterance is spoken, so the
        // times the speaker measured from its own start are shifted onto the stream's
        // timeline ([`SpokenUtterance::of`]).
        found.push(SpokenUtterance::of(speech, (start as u64) * 1000 / rate));
    }
    found
}

/// The sample index whose bit begins the next sync word at or after `from`, or `None`
/// where the rest of the stream holds none.
fn next_frame_start(samples: &[i16], from: usize) -> Option<usize> {
    let wanted = u64::from_be_bytes(SYNC);
    let mut window = 0u64;
    for (index, sample) in samples.iter().enumerate().skip(from) {
        window = (window << 1) | u64::from((*sample & 1) as u8);
        if index + 1 >= from + SYNC.len() * 8 && window == wanted {
            return Some(index + 1 - SYNC.len() * 8);
        }
    }
    None
}

/// The `count` bytes the least significant bits of the samples from `at` spell, or `None`
/// where the stream holds fewer samples than that.
fn bits_as_bytes(samples: &[i16], at: usize, count: usize) -> Option<Vec<u8>> {
    let end = at.checked_add(count.checked_mul(8)?)?;
    let bits = samples.get(at..end)?;
    Some(
        bits.chunks(8)
            .map(|chunk| {
                chunk
                    .iter()
                    .fold(0u8, |byte, sample| (byte << 1) | (*sample & 1) as u8)
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The samples of `pcm`, read back as the signed 16-bit little-endian values they
    /// carry — what a reader of the stream sees.
    fn samples_of(pcm: &[u8]) -> Vec<i16> {
        pcm.as_chunks::<2>()
            .0
            .iter()
            .map(|pair| i16::from_le_bytes(*pair))
            .collect()
    }

    /// A stream of `count` samples of a waveform, as a speaker's encoder would write one.
    fn stream(count: usize) -> Vec<u8> {
        (0..count)
            .flat_map(|index| {
                let sample = ((index as f32 * 0.07).sin() * 12_000.0) as i16;
                sample.to_le_bytes()
            })
            .collect()
    }

    /// Words with a millisecond apiece, enough to fill one frame.
    fn words(texts: &[&str]) -> Vec<SpokenWord> {
        texts
            .iter()
            .enumerate()
            .map(|(index, text)| SpokenWord {
                text: (*text).to_string(),
                start_ms: index as u64 * 300,
                end_ms: index as u64 * 300 + 250,
            })
            .collect()
    }

    /// RULE: what the speaker wrote into a stream is what the reader recovers from it,
    /// whatever the words and however many there are.
    #[test]
    fn a_stream_carries_back_the_words_written_into_it() {
        let cases: Vec<Vec<&str>> = vec![
            vec!["Patient"],
            vec!["Patient", "takes", "metformin", "500", "milligrams"],
            vec!["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"],
            // A word outside ASCII: the payload is UTF-8 and the times are numbers.
            vec!["Grüße", "世界"],
        ];
        for case in cases {
            let spoken = words(&case);
            let mut pcm = stream(200_000);
            assert!(
                write_into_pcm16le(&mut pcm, &spoken),
                "case {case:?}: the stream has room for the frame"
            );
            let recovered = spoken_utterances(&samples_of(&pcm), 16_000);
            assert_eq!(
                recovered.len(),
                1,
                "case {case:?}: expected one utterance, got {recovered:?}"
            );
            assert_eq!(
                recovered[0].words, spoken,
                "case {case:?}: expected {spoken:?}, got {:?}",
                recovered[0].words
            );
        }
    }

    /// RULE: what the speech declares about itself — the language it is spoken in and the
    /// voice that speaks it — rides in the samples with its words, and a stream spliced
    /// from two voices carries each utterance's own declaration.
    ///
    /// The rows differ along what the rule generalises over: both properties declared, one
    /// of them, neither, and a declaration outside ASCII.
    #[test]
    fn a_stream_carries_back_what_the_speech_declares_about_itself() {
        let rows: Vec<(&str, Option<&str>, Option<&str>)> = vec![
            ("both declared", Some("de-DE"), Some("Vicki")),
            ("the language alone", Some("ja-JP"), None),
            ("the voice alone", None, Some("Matthew")),
            ("neither", None, None),
            ("a declaration outside ASCII", Some("zh-CN"), Some("Zhiyǔ")),
        ];
        for (case, language, voice) in rows {
            let speech = SpokenSpeech {
                language: language.map(str::to_string),
                voice: voice.map(str::to_string),
                words: words(&["Patient", "takes", "metformin"]),
            };
            let mut pcm = stream(200_000);
            assert!(
                write_speech_into_pcm16le(&mut pcm, &speech),
                "case {case:?}: the stream has room for the frame"
            );
            let recovered = spoken_utterances(&samples_of(&pcm), 16_000);
            assert_eq!(
                recovered.len(),
                1,
                "case {case:?}: expected one utterance, got {recovered:?}"
            );
            assert_eq!(
                (
                    recovered[0].language.as_deref(),
                    recovered[0].voice.as_deref()
                ),
                (language, voice),
                "case {case:?}: expected {language:?} / {voice:?}, got {:?}",
                recovered[0]
            );
            assert_eq!(
                recovered[0].words, speech.words,
                "case {case:?}: expected the words beside the declaration, got {:?}",
                recovered[0].words
            );
        }
    }

    /// RULE: each utterance of a spliced stream keeps its OWN declaration, so a recording
    /// assembled from two voices says which stretch each of them speaks.
    #[test]
    fn a_spliced_stream_keeps_each_utterance_s_own_voice() {
        let mut head = stream(48_000);
        let mut tail = stream(48_000);
        assert!(
            write_speech_into_pcm16le(
                &mut head,
                &SpokenSpeech {
                    language: Some("en-US".to_string()),
                    voice: Some("Joanna".to_string()),
                    words: words(&["the", "patient", "arrived"]),
                }
            ),
            "the head is written"
        );
        assert!(
            write_speech_into_pcm16le(
                &mut tail,
                &SpokenSpeech {
                    language: Some("en-US".to_string()),
                    voice: Some("Matthew".to_string()),
                    words: words(&["and", "was", "seen"]),
                }
            ),
            "the tail is written"
        );
        let mut spliced = head.clone();
        spliced.extend_from_slice(&tail);
        let voices: Vec<Option<String>> = spoken_utterances(&samples_of(&spliced), 16_000)
            .into_iter()
            .map(|utterance| utterance.voice)
            .collect();
        assert_eq!(
            voices,
            vec![Some("Joanna".to_string()), Some("Matthew".to_string())],
            "expected each utterance's own voice in audio order, got {voices:?}"
        );
    }

    /// RULE: the words ride in the samples, so a stream spliced from several utterances
    /// carries every one of them, in audio order and on the stream's own timeline.
    #[test]
    fn a_spliced_stream_carries_every_utterance_in_order() {
        let first = words(&["Patient", "takes", "metformin"]);
        let second = words(&["for", "type", "2", "diabetes"]);
        let mut head = stream(48_000);
        let mut tail = stream(48_000);
        assert!(write_into_pcm16le(&mut head, &first), "the head is written");
        assert!(write_into_pcm16le(&mut tail, &second), "the tail is written");
        let mut spliced = head.clone();
        spliced.extend_from_slice(&tail);
        let recovered = spoken_utterances(&samples_of(&spliced), 16_000);
        assert_eq!(
            recovered.len(),
            2,
            "expected both utterances, got {recovered:?}"
        );
        let texts: Vec<&str> = recovered
            .iter()
            .flat_map(|utterance| utterance.words.iter().map(|word| word.text.as_str()))
            .collect();
        assert_eq!(
            texts,
            vec![
                "Patient",
                "takes",
                "metformin",
                "for",
                "type",
                "2",
                "diabetes"
            ],
            "expected the spliced order, got {texts:?}"
        );
        // 48000 samples at 16 kHz is three seconds in, so the second utterance's words
        // are timed from there.
        assert_eq!(
            recovered[1].start_ms, 3_000,
            "expected the second utterance three seconds in, got {}",
            recovered[1].start_ms
        );
        assert_eq!(
            recovered[1].words[0].start_ms, 3_000,
            "expected its first word on the stream's timeline, got {:?}",
            recovered[1].words[0]
        );
    }

    /// RULE: audio nobody wrote words into carries none, and neither does a stream whose
    /// samples were altered after they were written.
    #[test]
    fn audio_without_a_written_stream_carries_no_word() {
        let plain = stream(80_000);
        assert!(
            spoken_utterances(&samples_of(&plain), 16_000).is_empty(),
            "a plain waveform carries no word"
        );
        let mut written = stream(80_000);
        assert!(
            write_into_pcm16le(&mut written, &words(&["metformin", "twice", "daily"])),
            "the stream is written"
        );
        let mut damaged = samples_of(&written);
        // A lossy re-encoding keeps the sound and not the last bit of every sample: one
        // flipped bit inside the payload is enough for the CRC to refuse the frame.
        for sample in damaged.iter_mut().skip(200).take(64) {
            *sample ^= 1;
        }
        assert!(
            spoken_utterances(&damaged, 16_000).is_empty(),
            "a damaged frame is refused rather than half-read"
        );
    }

    /// Write `bytes` into the least significant bits of the samples of `pcm` from
    /// `at_sample`, which is how a frame reaches a stream — here spelling whatever the row
    /// wants a reader to find rather than a frame a speaker wrote.
    fn write_bits(pcm: &mut [u8], at_sample: usize, bytes: &[u8]) {
        for (index, bit) in bytes
            .iter()
            .flat_map(|byte| (0..8).rev().map(move |shift| (byte >> shift) & 1))
            .enumerate()
        {
            let byte = &mut pcm[(at_sample + index) * 2];
            *byte = (*byte & !1) | bit;
        }
    }

    /// RULE: a frame whose payload is not a reading of the words — times that are not
    /// times — is refused whole, so no word of it reaches a reader and no arithmetic on
    /// those times leaves its own type.
    #[test]
    fn a_frame_whose_times_are_not_times_is_refused() {
        let cases: Vec<(&str, Vec<SpokenWord>)> = vec![
            (
                "a word placed at the end of the number range",
                vec![SpokenWord {
                    text: "metformin".to_string(),
                    start_ms: u64::MAX,
                    end_ms: u64::MAX,
                }],
            ),
            (
                "a word placed past any recording's length",
                vec![SpokenWord {
                    text: "metformin".to_string(),
                    start_ms: MAX_WORD_MS,
                    end_ms: MAX_WORD_MS + 1,
                }],
            ),
            (
                "a word that ends before it begins",
                vec![SpokenWord {
                    text: "metformin".to_string(),
                    start_ms: 500,
                    end_ms: 100,
                }],
            ),
        ];
        for (case, spoken) in cases {
            let mut pcm = stream(80_000);
            assert!(
                write_into_pcm16le(&mut pcm, &spoken),
                "case {case:?}: the stream has room for the frame"
            );
            let recovered = spoken_utterances(&samples_of(&pcm), 16_000);
            assert!(
                recovered.is_empty(),
                "case {case:?}: expected the frame refused, got {recovered:?}"
            );
        }
        // The same frame with times a recording could have IS recovered, so the rows above
        // are refused for their times and not for how they were written.
        let mut pcm = stream(80_000);
        assert!(
            write_into_pcm16le(
                &mut pcm,
                &[SpokenWord {
                    text: "metformin".to_string(),
                    start_ms: 0,
                    end_ms: MAX_WORD_MS,
                }]
            ),
            "the stream has room for the frame"
        );
        assert_eq!(
            spoken_utterances(&samples_of(&pcm), 16_000).len(),
            1,
            "a word timed inside a recording's own length is recovered"
        );
    }

    /// RULE: a stream spelling a candidate frame at every turn carries no word and is
    /// examined once over — each candidate's bits are read, judged and left behind, so the
    /// reader cannot be made to read the same samples again by what a caller's media
    /// spells.
    #[test]
    fn a_stream_of_candidate_frames_carries_no_word() {
        let mut pcm = stream(200_000);
        // A sync word, a payload length just inside the ceiling and a checksum that
        // agrees with nothing — the shape that would cost the most to judge — repeated as
        // densely as one fits.
        let mut candidate = Vec::new();
        candidate.extend_from_slice(&SYNC);
        candidate.extend_from_slice(&(MAX_PAYLOAD_BYTES as u32 - 1).to_be_bytes());
        candidate.extend_from_slice(&0u32.to_be_bytes());
        let samples = pcm.len() / 2;
        let step = candidate.len() * 8;
        for at in (0..samples.saturating_sub(step)).step_by(step) {
            write_bits(&mut pcm, at, &candidate);
        }
        let recovered = spoken_utterances(&samples_of(&pcm), 16_000);
        assert!(
            recovered.is_empty(),
            "a stream of candidates carries no word, got {recovered:?}"
        );
    }

    /// RULE: a stream with no room for a whole frame is left as the synthesiser computed
    /// it, and an utterance with no word writes nothing.
    #[test]
    fn a_frame_is_written_only_where_it_fits_whole() {
        let spoken = words(&["Patient", "takes", "metformin"]);
        let too_short = frame(&spoken).len() * 8 - 1;
        let mut pcm = stream(too_short);
        let before = pcm.clone();
        assert!(
            !write_into_pcm16le(&mut pcm, &spoken),
            "a stream of {too_short} samples has no room for the frame"
        );
        assert_eq!(pcm, before, "nothing is written into a stream too short");
        let mut roomy = stream(too_short + 1);
        let untouched = roomy.clone();
        assert!(
            !write_into_pcm16le(&mut roomy, &[]),
            "an utterance with no word writes nothing"
        );
        assert_eq!(roomy, untouched, "and leaves every sample as it was");
    }

    /// RULE: what a speaker declares in a container's metadata is what a reader recovers
    /// from the media bytes, whatever the words, however many there are and whatever the
    /// container holds around the declaration.
    #[test]
    fn a_container_carries_back_the_speech_declared_in_its_metadata() {
        let cases: Vec<(&str, Vec<&str>)> = vec![
            ("one word", vec!["Patient"]),
            (
                "a dictated sentence",
                vec!["Please", "send", "12", "boxes", "today"],
            ),
            ("words outside ASCII", vec!["Grüße", "世界"]),
            ("many words", (0..200).map(|_| "word").collect()),
        ];
        for (case, texts) in cases {
            let spoken = words(&texts);
            let speech = SpokenSpeech {
                language: Some("en-US".to_string()),
                voice: Some("Joanna".to_string()),
                words: spoken.clone(),
            };
            let declared = speech_metadata(&speech)
                .unwrap_or_else(|| panic!("case {case:?}: speech with words is declarable"));
            // The declaration as a container carries it: text in a header, with the
            // container's own bytes before and after it — including bytes that spell
            // base64 letters themselves, which is what a page of the container behind the
            // declaration does.
            let mut media: Vec<u8> = b"ID3\x04\x00\x00\x00\x00\x01\x00TXXX\x03SPOKEN\x00".to_vec();
            media.extend_from_slice(declared.as_bytes());
            media.extend_from_slice(b"OggSmorecontainerbytes");
            media.extend_from_slice(&[0u8, 0xFF, 0xFB, 0x90]);
            let recovered = speech_in_metadata(&media)
                .unwrap_or_else(|| panic!("case {case:?}: the declaration is recovered"));
            assert_eq!(
                recovered.words, spoken,
                "case {case:?}: expected the declared words, got {:?}",
                recovered.words
            );
            assert_eq!(
                (recovered.language.as_deref(), recovered.voice.as_deref()),
                (Some("en-US"), Some("Joanna")),
                "case {case:?}: the declaration carries what the speech says about itself"
            );
        }
    }

    /// RULE: only a DECLARATION is read as one — media carrying none, a marker with
    /// nothing behind it, text that is not a frame and a frame whose checksum disagrees
    /// each yield no speech — and speech with no word declares nothing.
    #[test]
    fn media_declaring_no_speech_carries_no_word() {
        use ::base64::Engine as _;

        let speech = SpokenSpeech::of(&words(&["Patient", "takes", "metformin"]));
        let declared = speech_metadata(&speech).expect("speech with words is declarable");
        let frame = speech_frame(&speech);
        let mut damaged = frame.clone();
        let last = damaged.len() - 1;
        damaged[last] ^= 0x20;
        let cases: Vec<(&str, Vec<u8>)> = vec![
            ("no container at all", b"not audio at all".to_vec()),
            ("an empty object", Vec::new()),
            (
                "the marker with nothing behind it",
                SPEECH_METADATA_MARKER.as_bytes().to_vec(),
            ),
            (
                "the marker followed by other metadata",
                format!("{SPEECH_METADATA_MARKER}&&&not base64&&&").into_bytes(),
            ),
            (
                "a declaration whose payload was damaged",
                format!(
                    "{SPEECH_METADATA_MARKER}{}",
                    ::base64::engine::general_purpose::STANDARD.encode(&damaged)
                )
                .into_bytes(),
            ),
            (
                "a declaration of something that is not a frame",
                format!(
                    "{SPEECH_METADATA_MARKER}{}",
                    ::base64::engine::general_purpose::STANDARD.encode(b"not a frame at all")
                )
                .into_bytes(),
            ),
        ];
        for (case, media) in cases {
            let recovered = speech_in_metadata(&media);
            assert!(
                recovered.is_none(),
                "case {case:?}: expected no speech, got {recovered:?}"
            );
        }
        assert!(
            speech_metadata(&SpokenSpeech::default()).is_none(),
            "speech with no word declares nothing"
        );
        // The undamaged declaration IS recovered, so the rows above are refused for what
        // they carry and not because nothing was written.
        assert_eq!(
            speech_in_metadata(declared.as_bytes()).map(|speech| speech.words),
            Some(speech.words),
            "the declaration a speaker wrote is recovered"
        );
    }

    /// RULE: writing the words changes no sample by more than its last bit, so the
    /// waveform is heard as it was computed.
    #[test]
    fn writing_the_words_changes_only_the_last_bit() {
        let mut pcm = stream(60_000);
        let before = samples_of(&pcm);
        assert!(
            write_into_pcm16le(&mut pcm, &words(&["Patient", "takes", "metformin"])),
            "the stream is written"
        );
        for (index, (after, original)) in samples_of(&pcm).iter().zip(&before).enumerate() {
            let difference = (i32::from(*after) - i32::from(*original)).abs();
            assert!(
                difference <= 1,
                "sample {index}: expected a change of at most one step, got {difference} \
                 ({original} -> {after})"
            );
        }
    }
}
