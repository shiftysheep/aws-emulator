// SPDX-License-Identifier: CC0-1.0

//! What the AUDIO of a request is HEARD as.
//!
//! `RecognizeUtterance`'s `inputStream` carries "user input in PCM or Opus audio
//! format or text format as described in the requestContentType parameter", and
//! the turn taken from a spoken request is the same turn a typed one takes — once
//! the words are known. Deciding what they are is this module's work, and it is
//! done the way a closed-vocabulary recogniser does it:
//!
//! 1. the declared encoding is read off `requestContentType`, whose parameters
//!    say how the bytes are laid out ([`request_audio`]), and the samples are
//!    mixed to one channel and measured at [`ANALYSIS_RATE`];
//! 2. the signal is turned into a sequence of spectral readings — the energy in
//!    each of [`BANDS`] over a short window, moved along the signal — with the
//!    silence at either end dropped and the loudness normalised away, so what is
//!    compared is the SHAPE of what was said and not how loudly or how far from
//!    the microphone it was said;
//! 3. every reading the addressed bot could hear — the sample utterances of its
//!    intents, with each slot placeholder filled by a value that slot's type
//!    declares, and each of those values on its own — is spoken through the same
//!    acoustic model, at the pitch of the voice in the request ([`pitch_of`]),
//!    and measured the same way ([`hearable`]), which is the
//!    vocabulary a built locale defines and nothing wider: "interpret the user
//!    input using the machine learning model built for the bot";
//! 4. the input is aligned against each of them (dynamic time warping, which is
//!    what makes a slow and a fast delivery of one utterance the same reading)
//!    and the closest one is what was heard, with the closeness of the alignment
//!    as its `transcriptionConfidence`;
//! 5. a reading is the bot's own wording with the values of the slots it
//!    references filled in, and a VALUE is heard only where the stretch of the
//!    signal it stands at carries that value rather than merely being closest to
//!    one ([`heard_words`]) — which is decided against how closely, and how
//!    evenly, the bot's OWN words of that reading were heard, so that a short
//!    stretch is not held against a closeness a whole sentence's average reaches
//!    and no single stretch of it does: a caller who said a word the slot's type
//!    declares nowhere said no value of it, and the words around it stand on
//!    their own.
//!
//! So the transcript is COMPUTED from the samples: a different signal aligns
//! differently and is heard as something else, audio carrying no speech at all is
//! heard as nothing ([`Heard`] is then `None`), and a bot that declares no
//! utterance has nothing its locale can hear.
//!
//! The acoustic model is the emulator's own Amazon Polly synthesiser — the
//! source-filter model in
//! `service_com_amazonaws_polly_parrot_v1::ops::synthesize_speech`, reused here
//! rather than copied, so one description of how a phoneme sounds serves both
//! ends of a spoken turn.

use service_com_amazonaws_polly_parrot_v1::ops::synthesize_speech as synthesis;

use crate::state::bot_model::BotLocaleModel;

/// The rate every reading is measured at, in Hz.
///
/// The lowest rate the modelled request formats carry (`audio/lpcm;
/// sample-rate=8000`), so a stream that arrives at a higher one is measured at
/// this one and a stream that arrives at this one is measured as it came: the
/// readings of an input and of a candidate are then comparable whatever the
/// caller sent, and the band this rate carries (up to 4 kHz) holds the formants
/// that tell one speech sound from another.
pub const ANALYSIS_RATE: u32 = 8000;

/// The window one spectral reading is taken over, in samples at
/// [`ANALYSIS_RATE`] — 32 ms, long enough to hold several pitch periods of any
/// voice and short enough that one speech sound does not change inside it.
const FRAME_SAMPLES: usize = 256;

/// How far the window moves between readings, in samples at [`ANALYSIS_RATE`]
/// (16 ms), so successive readings overlap and a short sound is not stepped
/// over.
const HOP_SAMPLES: usize = 128;

/// The frequency bands each reading measures, in Hz: a filterbank over the band
/// [`ANALYSIS_RATE`] carries, narrow where the first formants of speech sit and
/// wider above them, as hearing itself is.
pub const BANDS: [(f32, f32); 12] = [
    (100.0, 200.0),
    (200.0, 300.0),
    (300.0, 400.0),
    (400.0, 550.0),
    (550.0, 700.0),
    (700.0, 900.0),
    (900.0, 1150.0),
    (1150.0, 1450.0),
    (1450.0, 1800.0),
    (1800.0, 2250.0),
    (2250.0, 2800.0),
    (2800.0, 3400.0),
];

/// How many frequencies inside one band its energy is measured at.
const PROBES_PER_BAND: usize = 2;

/// One spectral reading: the energy of each band of [`BANDS`].
type Reading = [f32; BANDS.len()];

/// The most seconds of audio one turn is heard from.
///
/// A turn is one utterance, and `RecognizeText` bounds the same utterance at
/// 1024 characters ([`crate::state::MAX_UTTERANCE_CHARS`]) — far less speech
/// than this. The payload is caller-supplied and the model cannot bound it, so
/// the reading stops here however long the stream is.
const MAX_AUDIO_SECONDS: usize = 15;

/// The most readings one locale's vocabulary offers, so the work of hearing one
/// turn is bounded by this emulator and not by how many values a bot declares.
const MAX_HEARABLE: usize = 48;

/// The most spectral readings of ONE signal that are aligned.
///
/// The alignment of two sequences costs the product of their lengths, and both
/// sides of it are caller-driven — the audio is the caller's payload and the
/// candidates are the bot's vocabulary — so the length of the longer side is
/// capped here: a turn is one utterance, and this is some six seconds of speech
/// at [`HOP_SAMPLES`], well past the longest sample utterance a bot declares. A
/// signal carrying more is aligned on its first readings rather than making one
/// request cost unbounded work.
const MAX_READING_FRAMES: usize = 384;

/// The most values one slot placeholder of a sample utterance is filled with.
///
/// The vocabulary itself is bounded ([`MAX_HEARABLE`]), and the expansion of one
/// utterance is bounded by that same figure as it is built, so this is not a
/// second, tighter bound on how many values of a slot's type may be SAID in its
/// position: a value the type answers that slot's own prompt with is a value the
/// same type is heard with inside the utterance that names the slot, and a cap
/// below the vocabulary's would leave the one hearable and the other not.
const MAX_SLOT_FILLS: usize = MAX_HEARABLE;

/// The most `{SlotName}` placeholders of ONE sample utterance that are filled.
///
/// The expansion of an utterance is the product of the values of the slots it
/// names, so the number of slots read out of it is capped as well as the values
/// per slot: an utterance naming more is read as far as this and no further.
const MAX_PLACEHOLDERS: usize = 4;

/// How quiet a window has to be, as a fraction of the loudest window, to be the
/// silence around an utterance rather than part of it.
const SILENCE_FRACTION: f32 = 0.05;

/// How many windows of speech a signal has to carry to be heard at all: below
/// this there is no utterance to align, only a click or a moment of noise.
const MIN_SPEECH_FRAMES: usize = 4;

/// How far below the loudest window of a signal a band's energy is treated as
/// carrying nothing, as a fraction of it (some 50 dB down).
///
/// The readings are compared on a logarithmic scale, which without a floor
/// magnifies the quietest parts of a signal — a channel's hiss, a coarse
/// quantiser's step — into a spectral shape of their own. The floor is relative
/// to the signal itself, so it says "far below what was said here" rather than
/// naming an absolute level a recording may sit anywhere around.
const SPECTRAL_FLOOR: f32 = 1e-5;

/// What was heard in the audio of a request.
#[derive(Debug, Clone)]
pub struct Heard {
    /// The words the audio was heard as — "the text used to process the request"
    /// (`RecognizeUtteranceResponse$inputTranscript`).
    pub transcript: String,
    /// How close the alignment that produced it was, as the modelled confidence
    /// "between 0.00 and 1.00" (`ConfidenceScore$score`).
    pub confidence: f64,
}

/// The layout of a LINEAR PCM request payload, as its content type declares it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinearPcm {
    /// Samples per second.
    pub sample_rate: u32,
    /// Bits per sample.
    pub sample_size_bits: u16,
    /// Interleaved channels.
    pub channel_count: u16,
    /// Whether each sample's bytes are most-significant first.
    pub big_endian: bool,
}

/// The audio encoding a request declares, of the ones
/// `RecognizeUtteranceRequest$requestContentType` lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequestAudio {
    /// One of the three PCM spellings of [`PCM_SPELLINGS`], whose parameters
    /// give the layout.
    LinearPcm(LinearPcm),
    /// The Opus one, [`OPUS_PREFIX`].
    Opus,
}

/// The LINEAR PCM spellings `requestContentType` lists, each with the sample
/// rate the prefix means on its own — "audio/l16; rate=16000; channels=1",
/// "audio/x-l16; sample-rate=16000; channel-count=1" and "audio/lpcm;
/// sample-rate=8000; sample-size-bits=16; channel-count=1; is-big-endian=false".
///
/// This and [`OPUS_PREFIX`] are the whole of the audio side of that member's
/// closed list, enumerated once: a request declaring anything else declares no
/// audio format this service reads.
pub const PCM_SPELLINGS: [(&str, u32); 3] = [
    ("audio/lpcm", 8000),
    ("audio/x-l16", 16000),
    ("audio/l16", 16000),
];

/// The OPUS encoding the same member lists:
/// `audio/x-cbr-opus-with-preamble;preamble-size=0;bit-rate=256000;frame-size-milliseconds=4`.
pub const OPUS_PREFIX: &str = "audio/x-cbr-opus-with-preamble";

/// Every audio prefix a REQUEST may declare: the PCM spellings and the Opus one,
/// read off the one enumeration above so no second copy of the member's list can
/// drift from it.
pub fn audio_request_prefixes() -> Vec<&'static str> {
    PCM_SPELLINGS
        .iter()
        .map(|(prefix, _)| *prefix)
        .chain([OPUS_PREFIX])
        .collect()
}

/// The encoding `content_type` declares, or `None` for a value that is none of
/// the audio prefixes the member lists.
///
/// "The header must start with one of the following prefixes", so the prefix
/// names the encoding and its parameters fill in the layout; a parameter the
/// value omits takes the default the member's own example carries, which is what
/// the prefix means on its own.
pub fn request_audio(content_type: &str) -> Option<RequestAudio> {
    let normalized = content_type.trim().to_ascii_lowercase();
    let mut parts = normalized.split(';');
    let media_type = parts.next().unwrap_or_default().trim().to_string();
    let parameters: Vec<(String, String)> = parts
        .filter_map(|parameter| {
            let (name, value) = parameter.split_once('=')?;
            Some((name.trim().to_string(), value.trim().to_string()))
        })
        .collect();
    let parameter = |names: &[&str]| -> Option<String> {
        parameters
            .iter()
            .find(|(name, _)| names.contains(&name.as_str()))
            .map(|(_, value)| value.clone())
    };
    let number = |names: &[&str], default: u32| -> u32 {
        parameter(names)
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(default)
    };

    if media_type.starts_with(OPUS_PREFIX) {
        return Some(RequestAudio::Opus);
    }
    // The PCM spellings, matched by prefix in the order they are enumerated so
    // the longer spelling wins over the shorter one it starts with. "PCM format,
    // audio data must be in little-endian byte order", so a value that does not
    // say otherwise is little-endian.
    let (_, default_rate) = PCM_SPELLINGS
        .iter()
        .find(|(prefix, _)| media_type.starts_with(prefix))?;
    // Every PCM spelling the member lists is 16-bit, which is what `audio/l16`
    // and `audio/x-l16` say in their own names and what the `audio/lpcm` example
    // carries as `sample-size-bits`.
    const DEFAULT_SAMPLE_SIZE_BITS: u32 = 16;
    Some(RequestAudio::LinearPcm(LinearPcm {
        sample_rate: number(&["rate", "sample-rate"], *default_rate).clamp(1, 192_000),
        sample_size_bits: u16::try_from(number(
            &["sample-size-bits"],
            DEFAULT_SAMPLE_SIZE_BITS,
        ))
        .unwrap_or(0),
        channel_count: u16::try_from(number(&["channels", "channel-count"], 1)).unwrap_or(1),
        big_endian: parameter(&["is-big-endian"]).as_deref() == Some("true"),
    }))
}

/// The audio a request declared is in a form this process reads no samples out
/// of, so nothing can be heard in it — a codec rather than a layout.
///
/// Carried as its own answer so it is never confused with a signal that was READ
/// and carried no speech: the one is a request this emulator cannot serve, the
/// other is a turn with nothing said in it.
#[derive(Debug, Clone)]
pub struct AudioUnreadable {
    /// What the request declared, the sentence's only variable part.
    declared: String,
}

impl AudioUnreadable {
    /// What to tell the caller: which encoding arrived and which ones are read.
    /// The wording is this emulator's own — what Amazon Lex V2 answers when its
    /// own speech recognition cannot read a stream is not a sentence this service
    /// has a recorded or documented form of.
    pub fn message(&self) -> String {
        format!(
            "requestContentType {} declares audio this emulator reads no samples out of; \
             send the utterance in one of the linear PCM encodings ({})",
            self.declared,
            PCM_SPELLINGS
                .iter()
                .map(|(prefix, _)| *prefix)
                .collect::<Vec<&str>>()
                .join(", ")
        )
    }
}

/// The reading the signal was heard as, with what the alignment that chose it
/// left behind: the reading's own audio, the readings taken of it, and the pairs
/// the signal was lined up with it by. Kept so the stretches of that reading are
/// read off the SAME alignment rather than off a second one
/// ([`heard_words`]).
struct Hearing {
    /// Which of the scored readings it is.
    at: usize,
    /// Its own audio, with WHEN each of its words is spoken in it.
    rendered: Spoken,
    /// The readings taken of that audio.
    reading: Readings,
    /// What the alignment lined up, pair by pair, and what each pair cost.
    path: Vec<(usize, usize, f32)>,
}

/// What the audio of this request is heard as, against the vocabulary of the
/// addressed locale: `Ok(Some(..))` for a signal a reading was aligned to,
/// `Ok(None)` for one that was read and carries no speech at all, and
/// [`AudioUnreadable`] for an encoding no samples can be read out of.
///
/// The reading the signal aligns most closely to is what was heard, less the
/// words of a slot VALUE the signal does not carry ([`heard_words`]) — and a
/// signal of which nothing is left is one nothing of the vocabulary was heard
/// in, which is the same answer as a signal carrying no speech.
pub fn heard(
    payload: &[u8],
    audio: RequestAudio,
    model: &BotLocaleModel,
) -> Result<Option<Heard>, AudioUnreadable> {
    let samples = samples(payload, audio)?;
    let Some(spoken) = readings_of(&samples) else {
        return Ok(None);
    };
    // The pitch of the voice in the request, which the readings of the
    // vocabulary are then spoken at ([`pitch_of`]).
    let pitch = pitch_of(&samples);
    // How far the signal sits from EVERY reading the locale can hear, which is
    // what says both which one it is and how much that reading stands out from
    // the rest ([`heard_words`]).
    let mut scored: Vec<(Hearable, f32)> = Vec::new();
    // The closest reading so far, with its own audio and the alignment the
    // signal made with it: the stretches of the reading that was heard are read
    // off the SAME alignment that chose it, rather than off a second one.
    let mut closest: Option<Hearing> = None;
    for candidate in hearable(model) {
        // A reading the synthesiser cannot speak, or that is too short to align,
        // offers nothing to compare the audio with.
        let Some(rendered) = spoken_words(&candidate.text(), pitch) else {
            continue;
        };
        let Some(reading) = readings_of(&rendered.samples) else {
            continue;
        };
        let path = alignment_path(&spoken.frames, &reading.frames);
        let distance = path_distance(&path, spoken.frames.len(), reading.frames.len());
        let at = scored.len();
        scored.push((candidate, distance));
        if closest
            .as_ref()
            .is_none_or(|held| distance < scored[held.at].1)
        {
            closest = Some(Hearing {
                at,
                rendered,
                reading,
                path,
            });
        }
    }
    let Some(heard) = closest else {
        return Ok(None);
    };
    let distance = scored[heard.at].1;
    // The words of that reading the signal actually carries: a slot VALUE is
    // part of it only where the stretch of the signal it stands at is that value
    // ([`heard_words`]).
    let transcript = heard_words(&scored, &heard);
    if transcript.is_empty() {
        return Ok(None);
    }
    Ok(Some(Heard {
        transcript,
        confidence: confidence(distance),
    }))
}

/// The lowest pitch a speaking voice is read at, in Hz, and the highest
/// ([`pitch_of`]): the range a human voice speaks in, below which a reading is
/// the period of something that is not a voice and above which it is a fraction
/// of one.
const PITCH_RANGE_HZ: (f32, f32) = (70.0, 400.0);

/// How many samples the pitch is read over: a stretch long enough to hold
/// several periods of the lowest voice ([`PITCH_RANGE_HZ`]) and short enough to
/// sit inside one sound, so the reading is of a voice and not of a sentence.
const PITCH_WINDOW_SAMPLES: usize = 2048;

/// The pitch of the voice `samples` carry, in Hz, or `None` for a signal no
/// period is found in.
///
/// How often the voice repeats itself, read off the loudest stretch of the
/// signal: the shift at which the signal most resembles itself is one period of
/// it, and its reciprocal is the frequency the voice speaks at. The readings of
/// the vocabulary are then spoken at THAT pitch, which is what makes the
/// comparison one of what was said rather than of who said it — the same reason
/// each reading has its loudness and its colour normalised away
/// ([`readings_of`]).
fn pitch_of(samples: &[f32]) -> Option<f32> {
    let shortest = (ANALYSIS_RATE as f32 / PITCH_RANGE_HZ.1) as usize;
    let longest = (ANALYSIS_RATE as f32 / PITCH_RANGE_HZ.0) as usize;
    if samples.len() <= longest * 2 {
        return None;
    }
    // The loudest stretch of the signal: where the voice is speaking rather than
    // pausing, so the period read is a period of speech.
    let window = PITCH_WINDOW_SAMPLES.min(samples.len() - longest);
    let at = samples
        .windows(window)
        .step_by(window.max(1))
        .enumerate()
        .max_by(|(_, left), (_, right)| {
            let energy = |frames: &&[f32]| frames.iter().map(|one| one * one).sum::<f32>();
            energy(left)
                .partial_cmp(&energy(right))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|(index, _)| index * window)?;
    let read = &samples[at..(at + window + longest).min(samples.len())];
    let mut resemblances: Vec<(usize, f32)> = Vec::new();
    for period in shortest..=longest {
        if read.len() <= period {
            break;
        }
        let pairs = read.len() - period;
        let (mut together, mut here, mut there) = (0.0f32, 0.0f32, 0.0f32);
        for index in 0..pairs {
            together += read[index] * read[index + period];
            here += read[index] * read[index];
            there += read[index + period] * read[index + period];
        }
        resemblances.push((period, together / (here * there).sqrt().max(f32::EPSILON)));
    }
    // A signal that repeats every period also repeats every two of them, so the
    // period of the VOICE is the shortest one the signal resembles itself at
    // nearly as closely as at any ([`PITCH_AGREEMENT`]) — without which a voice
    // is as readily read an octave below itself.
    let closest = resemblances
        .iter()
        .map(|(_, resemblance)| *resemblance)
        .fold(f32::MIN, f32::max);
    if closest <= 0.0 {
        return None;
    }
    resemblances
        .into_iter()
        .find(|(_, resemblance)| *resemblance >= closest * PITCH_AGREEMENT)
        .map(|(period, _)| ANALYSIS_RATE as f32 / period as f32)
}

/// How closely the signal has to resemble itself at a period, as a fraction of
/// the closest resemblance any period reaches, for that period to be the
/// voice's own ([`pitch_of`]).
const PITCH_AGREEMENT: f32 = 0.85;

/// How far above the bot's own wording the stretch of a signal a slot VALUE
/// stands at may be heard before the value is not what was said there, as a
/// multiple of what averaging that many windows of the wording itself varies by
/// ([`value_level`]).
///
/// A CHOSEN figure, this emulator's own: a recogniser decides what it heard
/// against a vocabulary, so it also has to decide what it did NOT hear, and
/// Amazon Lex V2 publishes no threshold for that. What it compares is like with
/// like — two stretches of ONE reading, spoken in one voice and aligned in one
/// alignment — and it is stated in the wording's OWN variation rather than as a
/// fixed ratio, so a signal heard almost exactly admits almost nothing and one
/// heard unevenly, as a voice far from the synthesiser's own is, admits as much
/// as it is itself uneven. Two of that variation is the usual reading of "more
/// than the unevenness explains": a value the caller said is heard within it,
/// whoever is speaking, while a word the slot's type declares nowhere stands
/// above it. What a word the type does not declare but SOUNDS like one of its
/// values is heard as is the acoustic model's answer, as it is for any
/// recogniser.
const FILL_AGREEMENT: f32 = 2.0;

/// How closely a stretch of a reading has to be heard to be those words
/// themselves, whatever the wording around it cost, as the distance per window
/// of it.
///
/// A CHOSEN figure, this emulator's own, and the floor under [`FILL_TOLERANCE`]:
/// where a signal is heard almost exactly — a caller who sent what this
/// emulator's own synthesiser produced — every stretch of it costs next to
/// nothing, and the RATIO between two such stretches is noise rather than
/// evidence. Below this level a value is what was said; above it the ratio
/// decides.
const FILL_FLOOR: f32 = 3.0;

/// How much closer than the next value of the same slot a value said ON ITS OWN
/// has to be heard for it to be the one that was said, as a fraction of that
/// one's distance.
///
/// A CHOSEN figure, this emulator's own, and what stands in for
/// [`value_level`] where the reading is all value and carries no wording to
/// hear the value against: the readings that differ only in which value fills
/// the slot are what the caller might have said, so the one heard has to STAND
/// OUT among them. A value said is heard markedly closer than any other value of
/// its type, while a word the type declares nowhere is no nearer one value than
/// another and the recogniser has no evidence for any of them.
const FILL_MARGIN: f32 = 0.88;

/// The words of the reading at `at` of `scored` that the signal carries.
///
/// Every reading the vocabulary offers is the bot's own wording with the values
/// of the slots it references filled in, and the two are heard differently: the
/// wording is what the locale was built with, while a value is one of several
/// the reading could have been filled with and is heard only where the signal
/// carries THAT value. So the signal is lined up against the audio of the
/// reading once, what each stretch of the reading cost to hear is read off that
/// alignment, and the value is held against the bot's own wording
/// ([`value_level`], with [`FILL_FLOOR`] under it) — cost per window on both
/// sides, so a long stretch of wording counts for more than a one-word one and
/// neither is read off a different alignment.
///
/// A value said is kept, and a stretch of the signal the value does not account
/// for — a word of the caller's own that the slot's type declares nowhere — is
/// heard as no word at all, leaving the wording around it standing. A recogniser
/// that never rejects would hear every utterance as some value of the slot type,
/// which is to answer with a value the caller never said.
///
/// A reading that is ALL value (a value said on its own, as the answer to a
/// slot's prompt) has no wording to hear the value against, and neither has one
/// whose words cannot be placed in its own audio: the value is then held against
/// the OTHER values of its slot instead ([`FILL_MARGIN`]), and against
/// [`FILL_FLOOR`] alone where its type declares no other value.
fn heard_words(scored: &[(Hearable, f32)], heard: &Hearing) -> String {
    let Some((candidate, distance)) = scored.get(heard.at) else {
        return String::new();
    };
    let runs = candidate.runs();
    if !runs.iter().any(|(_, filled)| *filled) {
        return candidate.text();
    }
    // What each stretch of the reading cost to hear: how far the signal sat from
    // the reading's own audio over the windows that stretch is spoken in. A
    // reading whose words cannot be placed in its own audio is not measured this
    // way at all.
    let costs = run_costs(candidate, &runs, heard).unwrap_or_default();
    // How closely the bot's OWN wording was heard, window by window — what a
    // value's stretch is held against, since a signal that is far from the
    // vocabulary everywhere is not evidence against the value in particular.
    let wording: Vec<f32> = costs
        .iter()
        .filter(|run| runs.iter().any(|(held, filled)| *held == run.range && !*filled))
        .flat_map(|run| run.windows.iter().copied())
        .collect();
    let wording_heard = heard_as(&wording);

    let mut dropped: Vec<std::ops::Range<usize>> = Vec::new();
    for (which, (range, _)) in runs.iter().filter(|(_, filled)| *filled).enumerate() {
        let stretch = costs.iter().find(|run| run.range == *range);
        let owed = stretch
            .zip(wording_heard)
            .map(|(stretch, heard)| value_level(heard, stretch.windows.len()));
        match (stretch.map(RunCost::per_window), owed) {
            // Heard markedly worse than the wording around it, and not heard so
            // closely that it is those words whatever the wording cost
            // ([`FILL_FLOOR`]).
            (Some(heard), Some(owed)) => {
                if heard > owed && heard > FILL_FLOOR {
                    dropped.push(range.clone());
                }
            }
            // Nothing of the bot's own to hear it against: heard no more closely
            // than another value of the same slot — or, where the slot's type
            // declares no other value to tell it from, not heard closely enough
            // to be those words in its own right ([`FILL_FLOOR`]).
            _ => {
                let heard = match runner_up(scored, candidate, which) {
                    Some(next) => *distance <= next * FILL_MARGIN,
                    None => *distance <= FILL_FLOOR,
                };
                if !heard {
                    dropped.push(range.clone());
                }
            }
        }
    }
    candidate
        .words
        .iter()
        .enumerate()
        .filter(|(index, _)| !dropped.iter().any(|range| range.contains(index)))
        .map(|(_, word)| word.as_str())
        .collect::<Vec<&str>>()
        .join(" ")
}

/// What one stretch of a reading cost to hear.
struct RunCost {
    /// Which words of the reading the stretch is.
    range: std::ops::Range<usize>,
    /// How far the signal sat from the reading's own audio over each of the
    /// windows the alignment lined up there. How MANY those are is what makes two
    /// stretches of different length comparable, and how they vary is what says
    /// how evenly the reading was heard ([`heard_as`]).
    windows: Vec<f32>,
}

impl RunCost {
    /// What the stretch cost per window of it.
    fn per_window(&self) -> f32 {
        self.windows.iter().sum::<f32>() / self.windows.len().max(1) as f32
    }
}

/// What each stretch of `candidate` cost to hear, read off the alignment that
/// heard it ([`Hearing`]), or `None` for a reading whose words cannot be placed
/// in its own audio.
fn run_costs(
    candidate: &Hearable,
    runs: &[(std::ops::Range<usize>, bool)],
    heard: &Hearing,
) -> Option<Vec<RunCost>> {
    // The audio of the reading says WHEN each of its words is spoken, so it has
    // to carry one word for each word of the reading for a stretch of it to be
    // found at all.
    if heard.rendered.words.len() != candidate.words.len() {
        return None;
    }
    let mut costs: Vec<RunCost> = Vec::new();
    for (range, _) in runs {
        let frames = word_frames(&heard.rendered.words[range.clone()], heard.reading.first);
        if frames.is_empty() {
            continue;
        }
        let lined_up: Vec<f32> = heard
            .path
            .iter()
            .filter(|(_, at, _)| frames.contains(at))
            .map(|(_, _, cost)| *cost)
            .collect();
        if lined_up.is_empty() {
            continue;
        }
        costs.push(RunCost {
            range: range.clone(),
            windows: lined_up,
        });
    }
    Some(costs)
}

/// How the bot's OWN wording was heard: what one window of it cost on average,
/// and how far from that the windows of it sat — or `None` for a reading with no
/// wording of the bot's own to read it off.
fn heard_as(wording: &[f32]) -> Option<(f32, f32)> {
    if wording.is_empty() {
        return None;
    }
    let middle = wording.iter().sum::<f32>() / wording.len() as f32;
    let spread = (wording
        .iter()
        .map(|cost| (cost - middle) * (cost - middle))
        .sum::<f32>()
        / wording.len() as f32)
        .sqrt();
    Some((middle, spread))
}

/// How closely a slot VALUE spoken over `windows` windows has to have been heard,
/// per window of its stretch, to be a value the signal carries rather than one it
/// merely sits closest to.
///
/// The bot's own words are the measure, because they are words the caller
/// certainly said if this reading is what was said at all: a value heard as
/// closely as they were is a value that was said, and one heard markedly worse is
/// a word of the caller's own that the slot's type declares nowhere.
///
/// What "as closely as" means depends on HOW LONG the stretch is. The windows of
/// one reading are not heard equally closely — a steady vowel aligns cheaply
/// while a boundary between two sounds costs whatever the alignment puts there —
/// so the average over a stretch of a few windows carries much more of that
/// unevenness than the average over a whole sentence does, and a one-word value
/// held against a sentence's average is held against a closeness no few windows
/// of that sentence reach. The level is therefore the wording's own average plus
/// what averaging THIS many windows of wording would vary by
/// ([`FILL_AGREEMENT`] of that variation): a stretch is evidence against the
/// value only where it stands above the wording by more than the unevenness of
/// the wording itself explains.
fn value_level((middle, spread): (f32, f32), windows: usize) -> f32 {
    middle + FILL_AGREEMENT * spread / (windows.max(1) as f32).sqrt()
}

/// How far the signal sat from the closest reading that says what `candidate`
/// says but fills its `which`th slot with ANOTHER value of that slot, or `None`
/// where the vocabulary offers no such reading — a slot whose type declares one
/// value alone leaves nothing to tell it from, and the value is then held
/// against [`FILL_FLOOR`] instead.
fn runner_up(scored: &[(Hearable, f32)], candidate: &Hearable, which: usize) -> Option<f32> {
    scored
        .iter()
        .filter(|(held, _)| held.varies_from(candidate, which))
        .map(|(_, distance)| *distance)
        .fold(None, |closest: Option<f32>, distance| {
            Some(closest.map_or(distance, |closest| closest.min(distance)))
        })
}

/// The windows of a synthesized reading the words `words` are spoken over, as
/// indices into the readings taken of it (`first` being the window the first of
/// those readings was taken at).
fn word_frames(
    words: &[::service_common::spoken_audio::SpokenWord],
    first: usize,
) -> std::ops::Range<usize> {
    let frame_at = |ms: u64| -> usize {
        // The window at `at` covers the samples from `at * HOP_SAMPLES`, so the
        // instant it is centred on is half a window past that.
        let sample = ms as f32 * ANALYSIS_RATE as f32 / 1000.0;
        let at = ((sample - FRAME_SAMPLES as f32 / 2.0).max(0.0) / HOP_SAMPLES as f32).round();
        (at as usize).saturating_sub(first)
    };
    let start = words.iter().map(|word| frame_at(word.start_ms)).min();
    let end = words.iter().map(|word| frame_at(word.end_ms)).max();
    match (start, end) {
        (Some(start), Some(end)) => start..end,
        _ => 0..0,
    }
}

/// The best alignment between two sequences of readings, as the pairs it lines
/// up and what each of them cost: (the reading of the left sequence, the reading
/// of the right one, how far apart the two are).
///
/// The dynamic time warping itself, kept pair by pair: [`path_distance`] is
/// what this alignment cost, and [`heard_words`] reads off it what one STRETCH
/// of a reading cost to hear.
fn alignment_path(left: &[Reading], right: &[Reading]) -> Vec<(usize, usize, f32)> {
    let mut costs: Vec<Vec<f32>> = vec![vec![f32::INFINITY; right.len() + 1]; left.len() + 1];
    costs[0][0] = 0.0;
    for (row, one) in left.iter().enumerate() {
        for (column, other) in right.iter().enumerate() {
            let best = costs[row][column]
                .min(costs[row][column + 1])
                .min(costs[row + 1][column]);
            costs[row + 1][column + 1] = best + step(one, other);
        }
    }
    let mut path: Vec<(usize, usize, f32)> = Vec::new();
    let (mut row, mut column) = (left.len(), right.len());
    while row > 0 && column > 0 {
        path.push((
            row - 1,
            column - 1,
            step(&left[row - 1], &right[column - 1]),
        ));
        let diagonal = costs[row - 1][column - 1];
        let up = costs[row - 1][column];
        let across = costs[row][column - 1];
        if diagonal <= up && diagonal <= across {
            row -= 1;
            column -= 1;
        } else if up <= across {
            row -= 1;
        } else {
            column -= 1;
        }
    }
    path
}

/// The mono samples of `payload`, measured at [`ANALYSIS_RATE`].
///
/// [`AudioUnreadable`] for a payload whose declared encoding this process reads
/// no samples out of: the Opus one, whose frames are a codec's and not a
/// layout's, and a PCM sample size the three PCM spellings do not carry. Such a
/// request is answered as one this emulator cannot serve, never as a signal that
/// carried no speech.
fn samples(payload: &[u8], audio: RequestAudio) -> Result<Vec<f32>, AudioUnreadable> {
    let RequestAudio::LinearPcm(layout) = audio else {
        return Err(AudioUnreadable {
            declared: OPUS_PREFIX.to_string(),
        });
    };
    let channels = usize::from(layout.channel_count.max(1));
    let frame = match layout.sample_size_bits {
        8 => 1usize,
        16 => 2,
        bits => {
            return Err(AudioUnreadable {
                declared: format!("a sample size of {bits} bits"),
            })
        }
    };
    let stride = frame * channels;
    // The reading stops at the bound whatever the stream carries past it.
    let limit = MAX_AUDIO_SECONDS
        .saturating_mul(usize::try_from(layout.sample_rate).unwrap_or(1))
        .saturating_mul(stride);
    let read = &payload[..payload.len().min(limit)];
    let mut samples: Vec<f32> = Vec::with_capacity(read.len() / stride.max(1));
    for group in read.chunks_exact(stride) {
        let mixed: f32 = group
            .chunks_exact(frame)
            .map(|sample| match (frame, layout.big_endian) {
                (1, _) => f32::from(sample[0] as i8) / f32::from(i8::MAX),
                (_, true) => {
                    f32::from(i16::from_be_bytes([sample[0], sample[1]])) / f32::from(i16::MAX)
                }
                _ => f32::from(i16::from_le_bytes([sample[0], sample[1]])) / f32::from(i16::MAX),
            })
            .sum::<f32>()
            / channels as f32;
        samples.push(mixed);
    }
    Ok(measured_at_analysis_rate(samples, layout.sample_rate))
}

/// `samples`, taken at `rate`, as samples at [`ANALYSIS_RATE`]: the value at
/// each new instant read off the two original samples around it, which is what
/// keeps the shape of the signal when the rate changes.
fn measured_at_analysis_rate(samples: Vec<f32>, rate: u32) -> Vec<f32> {
    if rate == ANALYSIS_RATE || samples.len() < 2 {
        return samples;
    }
    let ratio = f64::from(ANALYSIS_RATE) / f64::from(rate.max(1));
    // The count is bounded explicitly, not only by the bound the reader above
    // applies to the bytes it reads: the rate a request DECLARES is caller input,
    // and a very low one would otherwise multiply a short payload into a long
    // signal.
    let limit = MAX_AUDIO_SECONDS.saturating_mul(ANALYSIS_RATE as usize);
    let count = (((samples.len() as f64) * ratio) as usize).min(limit);
    (0..count)
        .map(|index| {
            let at = index as f64 / ratio;
            let left = at.floor() as usize;
            let fraction = (at - at.floor()) as f32;
            let first = samples[left.min(samples.len() - 1)];
            let second = samples[(left + 1).min(samples.len() - 1)];
            first + (second - first) * fraction
        })
        .collect()
}

/// The readings of one signal, with WHERE in the signal they begin.
///
/// The silence around an utterance is not part of it, so the first reading is
/// not the first window of the signal: `first` is the window it was taken at,
/// which is what relates a reading back to an instant of the signal — the
/// instant one WORD of a synthesized candidate is spoken at
/// ([`word_frames`]).
struct Readings {
    /// The readings themselves, in order.
    frames: Vec<Reading>,
    /// The window of the signal the first of them was taken at.
    first: usize,
}

/// The readings of `samples` ([`Readings`]), or `None` for a signal carrying no
/// speech at all.
fn readings_of(samples: &[f32]) -> Option<Readings> {
    if samples.len() < FRAME_SAMPLES {
        return None;
    }
    let window: Vec<f32> = (0..FRAME_SAMPLES)
        .map(|index| {
            // A raised-cosine taper, so the ends of the window do not smear
            // energy across the spectrum.
            0.5 * (1.0
                - (2.0 * std::f32::consts::PI * index as f32 / FRAME_SAMPLES as f32).cos())
        })
        .collect();
    let mut powers: Vec<Reading> = Vec::new();
    let mut loudness: Vec<f32> = Vec::new();
    let mut tapered = vec![0.0f32; FRAME_SAMPLES];
    let mut at = 0usize;
    while at + FRAME_SAMPLES <= samples.len() {
        for (index, slot) in tapered.iter_mut().enumerate() {
            *slot = samples[at + index] * window[index];
        }
        let mut reading = [0.0f32; BANDS.len()];
        for (band, (low, high)) in BANDS.iter().enumerate() {
            let mut power = 0.0f32;
            for probe in 0..PROBES_PER_BAND {
                let fraction = (probe as f32 + 0.5) / PROBES_PER_BAND as f32;
                power += band_power(&tapered, low + (high - low) * fraction);
            }
            reading[band] = power / PROBES_PER_BAND as f32;
        }
        loudness.push(reading.iter().sum::<f32>());
        powers.push(reading);
        at += HOP_SAMPLES;
    }

    // The silence around an utterance is not part of it: a window far quieter
    // than the loudest one carries no speech, and only the stretch between the
    // first and the last window that does is aligned.
    let loudest = loudness.iter().fold(0.0f32, |top, one| top.max(*one));
    if loudest <= f32::EPSILON {
        return None;
    }
    let floor = loudest * SILENCE_FRACTION;
    let first = loudness.iter().position(|one| *one > floor)?;
    let last = loudness.iter().rposition(|one| *one > floor)?;
    let speech = &powers[first..=last];
    if speech.len() < MIN_SPEECH_FRAMES {
        return None;
    }
    // The alignment below costs the product of the two sequences' lengths, so the
    // readings one signal contributes to it are bounded ([`MAX_READING_FRAMES`]).
    let speech = &speech[..speech.len().min(MAX_READING_FRAMES)];

    // Each reading is the logarithm of the energies — the scale a spectrum is
    // compared on — with its own mean removed, which is what makes a loud and a
    // quiet delivery of one utterance the same reading, and with each band's
    // mean over the utterance removed too, which is what makes a microphone that
    // colours the signal one that does not.
    //
    // The logarithm is taken over a FLOOR proportional to the loudest window of
    // this signal ([`SPECTRAL_FLOOR`]): a band far below the utterance's own
    // level carries no speech, and without the floor the logarithm would magnify
    // whatever noise sits there — the hiss of a channel or the step of a coarse
    // quantiser — into a shape of its own.
    let floor_power = loudest * SPECTRAL_FLOOR;
    let mut readings: Vec<Reading> = speech
        .iter()
        .map(|reading| {
            let mut logged = [0.0f32; BANDS.len()];
            for (band, energy) in reading.iter().enumerate() {
                logged[band] = (energy + floor_power).ln();
            }
            let mean = logged.iter().sum::<f32>() / BANDS.len() as f32;
            for value in logged.iter_mut() {
                *value -= mean;
            }            logged
        })
        .collect();
    for band in 0..BANDS.len() {
        let mean = readings.iter().map(|reading| reading[band]).sum::<f32>() / readings.len() as f32;
        for reading in readings.iter_mut() {
            reading[band] -= mean;
        }
    }
    Some(Readings {
        frames: readings,
        first,
    })
}

/// The energy of a tapered window at `frequency`, in Hz — one resonance of the
/// signal, computed over the window itself rather than over a transform of the
/// whole of it.
fn band_power(tapered: &[f32], frequency: f32) -> f32 {
    let angle = 2.0 * std::f32::consts::PI * frequency / ANALYSIS_RATE as f32;
    let coefficient = 2.0 * angle.cos();
    let mut last = 0.0f32;
    let mut before = 0.0f32;
    for sample in tapered {
        let next = sample + coefficient * last - before;
        before = last;
        last = next;
    }
    (last * last + before * before - coefficient * last * before).max(0.0)
}

/// How far two readings are apart: the distance between the energies they
/// measured, band by band.
fn step(one: &Reading, other: &Reading) -> f32 {
    one.iter()
        .zip(other.iter())
        .map(|(a, b)| (a - b) * (a - b))
        .sum::<f32>()
        .sqrt()
}

/// How far apart two sequences of readings are, as the best alignment between
/// them costs per step.
///
/// Dynamic time warping: each reading of one sequence is matched to one or more
/// readings of the other, in order, and the alignment that costs least is the
/// distance — so one utterance spoken slowly and the same utterance spoken
/// quickly are close, which a reading-by-reading comparison would call far
/// apart. The alignment is [`alignment_path`]'s and this is what it cost, over
/// the readings the two sequences hold between them.
fn path_distance(path: &[(usize, usize, f32)], left: usize, right: usize) -> f32 {
    if path.is_empty() || left + right == 0 {
        return f32::MAX;
    }
    let total: f32 = path.iter().map(|(_, _, cost)| *cost).sum();
    if !total.is_finite() {
        return f32::MAX;
    }
    total / (left + right) as f32
}

/// The confidence an alignment of this cost carries, as the modelled
/// `transcriptionConfidence` "between 0.00 and 1.00": a reading that aligns at
/// no cost is certain, and one that aligns badly is reported as the poor reading
/// it is rather than as a certainty.
fn confidence(distance: f32) -> f64 {
    let score = 1.0 / (1.0 + f64::from(distance.max(0.0)));
    // Two decimals, the precision Amazon Lex V2 reports a confidence to.
    (score * 100.0).round() / 100.0
}

/// A reading spoken through the acoustic model: its samples, and WHEN each of
/// its words is spoken in them.
struct Spoken {
    /// The samples, at [`ANALYSIS_RATE`].
    samples: Vec<f32>,
    /// The words the samples carry, each with the stretch of them it is spoken
    /// over — the synthesiser's own account of what it produced
    /// (`plan::Utterance::spoken`), so no second reckoning here can disagree
    /// with the audio about where a word sits in it.
    words: Vec<::service_common::spoken_audio::SpokenWord>,
}

/// `text` spoken through the acoustic model ([`Spoken`]) at `pitch`, or `None`
/// for text the synthesiser cannot plan.
fn spoken_words(text: &str, pitch: Option<f32>) -> Option<Spoken> {
    let utterance =
        synthesis::plan::plan(text, "text", &synthesis::lexicon::Lexicons::default()).ok()?;
    let samples = synthesis::render::render(
        &utterance,
        ANALYSIS_RATE,
        // The reading is of WHAT was said and not of who said it: it is spoken
        // at the pitch of the voice in the request where that was read
        // ([`pitch_of`]), and otherwise in the middle of the range a voice can
        // sit at, each window's loudness and each band's colour being
        // normalised away in any case.
        match pitch {
            Some(f0_hz) => synthesis::render::Timbre {
                f0_hz: f0_hz.clamp(PITCH_RANGE_HZ.0, PITCH_RANGE_HZ.1),
            },
            None => synthesis::render::Timbre::for_gender(None),
        },
    );
    Some(Spoken {
        samples,
        words: utterance.spoken,
    })
}

/// One reading the addressed locale can hear: its words, and which of them a
/// slot VALUE stands in for.
///
/// A sample utterance is heard with each `{SlotName}` placeholder filled by a
/// value that slot's type names ([`fillings`]), so part of the reading is the
/// bot's own wording and part of it is a value the user would have had to SAY
/// for that reading to be what he said. The two are kept apart here because they
/// are verified apart: the wording is the bot's, while a value is only heard
/// where the signal carries it ([`heard_words`]).
#[derive(Debug, Clone)]
pub struct Hearable {
    /// The words of the reading, in the order they are said.
    words: Vec<String>,
    /// For each word, whether it came from filling a slot placeholder with a
    /// value of that slot's type.
    filled: Vec<bool>,
    /// The sample utterance this reading was filled from, as the bot author
    /// wrote it, and the empty string for a value said on its OWN: it is what
    /// makes two readings alternatives of one another, the same words of the bot
    /// with another value in a slot's place.
    sample: String,
    /// The values filled in, one per stretch of filled words, in the order they
    /// are said.
    fills: Vec<Fill>,
}

/// One value filled into a reading: the slot it is a value of, and the value.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Fill {
    /// The slot whose type declares the value.
    slot: String,
    /// The value itself, as that type names it.
    value: String,
}

impl Hearable {
    /// The reading `text` is, every word of it the bot's own wording.
    fn of(text: &str) -> Self {
        let words: Vec<String> = text.split_whitespace().map(str::to_string).collect();
        let filled = vec![false; words.len()];
        Self {
            words,
            filled,
            sample: String::new(),
            fills: Vec::new(),
        }
    }

    /// The words of the reading, as the text the acoustic model speaks and the
    /// transcript of a turn carries.
    pub fn text(&self) -> String {
        self.words.join(" ")
    }

    /// Append the words of `text`, saying whether a slot value is what they
    /// stand for.
    fn push(&mut self, text: &str, filled: bool) {
        for word in text.split_whitespace() {
            self.words.push(word.to_string());
            self.filled.push(filled);
        }
    }

    /// This reading with `words` appended as the words `value` of `slot` is said
    /// as.
    fn with_fill(&self, slot: &str, value: &str, words: &str) -> Self {
        let mut reading = self.clone();
        reading.push(words, true);
        reading.fills.push(Fill {
            slot: slot.to_string(),
            value: value.to_string(),
        });
        reading
    }

    /// This reading as one filled from `sample`.
    fn filled_from(mut self, sample: &str) -> Self {
        self.sample = sample.to_string();
        self
    }

    /// Does this reading say what `other` says but for the value in its `which`th
    /// slot — the same wording, the same values in its other slots, and another
    /// value of that one?
    fn varies_from(&self, other: &Hearable, which: usize) -> bool {
        if self.sample != other.sample || self.fills.len() != other.fills.len() {
            return false;
        }
        let (Some(mine), Some(theirs)) = (self.fills.get(which), other.fills.get(which)) else {
            return false;
        };
        mine.slot == theirs.slot
            && mine.value != theirs.value
            && self
                .fills
                .iter()
                .zip(other.fills.iter())
                .enumerate()
                .all(|(at, (mine, theirs))| at == which || mine == theirs)
    }

    /// The runs of words this reading is made of, each as (the words' index
    /// range, whether a slot value is what they stand for): the maximal
    /// stretches of wording and of filled value, in the order they are said.
    fn runs(&self) -> Vec<(std::ops::Range<usize>, bool)> {
        let mut runs: Vec<(std::ops::Range<usize>, bool)> = Vec::new();
        for (index, filled) in self.filled.iter().enumerate() {
            match runs.last_mut() {
                Some((range, held)) if held == filled => range.end = index + 1,
                _ => runs.push((index..index + 1, *filled)),
            }
        }
        runs
    }
}

/// Everything the addressed locale can hear.
///
/// "Interpret the user input using the machine learning model built for the bot":
/// what a built locale can hear is what it was built with — the sample utterances
/// of its intents, with each `{SlotName}` placeholder filled by a value that
/// slot's TYPE names ([`slot_readings`]), and each of those values on its own,
/// which is what an answer to a slot prompt is. Bounded by [`MAX_HEARABLE`], so a
/// locale with a large vocabulary costs one turn no more than a small one.
pub fn hearable(model: &BotLocaleModel) -> Vec<Hearable> {
    let mut readings: Vec<Hearable> = Vec::new();
    for intent in &model.intents {
        for sample in &intent.sample_utterances {
            for filled in fillings(sample, intent) {
                offer(filled, &mut readings);
            }
        }
    }
    for intent in &model.intents {
        for slot in &intent.slots {
            // What may be said for the slot, from its own type ([`slot_readings`]):
            // one reading each, as an answer to that slot's prompt is. The whole
            // of such a reading is the value, so there is no wording of the bot's
            // beside it to hear it against.
            for value in slot_readings(slot) {
                offer(
                    Hearable::of("").with_fill(&slot.name, &value, &value),
                    &mut readings,
                );
            }
            // A synonym the bot author wrote resolves to the value it is a
            // synonym of, so it is said for the slot as that value is.
            for value in slot
                .slot_type
                .iter()
                .flat_map(|slot_type| slot_type.values.iter())
            {
                for synonym in &value.synonyms {
                    offer(
                        Hearable::of("").with_fill(&slot.name, &value.value, synonym),
                        &mut readings,
                    );
                }
            }
        }
    }
    readings
}

/// The values one slot's type names, as the readings that fill that slot's
/// placeholder and answer its prompt.
///
/// What may be said in a slot's position is its TYPE's business: for a type the
/// bot declares it is the vocabulary the bot author wrote, and for one Amazon Lex
/// supplies it is that type's own catalogue
/// ([`crate::state::built_in_slot_types::hearable_values`]), since the bot holds
/// no vocabulary for it. A slot naming no type at all, and one whose type names
/// no values this service can enumerate, has no reading here.
fn slot_readings(slot: &crate::state::bot_model::ModelSlot) -> Vec<String> {
    match slot.slot_type.as_ref() {
        Some(slot_type) => slot_type
            .values
            .iter()
            .map(|value| value.value.clone())
            .collect(),
        None => built_in_readings(slot),
    }
}

/// The values the BUILT-IN type this slot names can be answered with, or none for
/// a slot that names no built-in type.
fn built_in_readings(slot: &crate::state::bot_model::ModelSlot) -> Vec<String> {
    slot.built_in_slot_type
        .as_deref()
        .map(|built_in| {
            crate::state::built_in_slot_types::hearable_values(built_in)
                .iter()
                .map(|value| (*value).to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Add one reading to the vocabulary, unless it is empty, already offered (the
/// same words through another intent or another value) or past
/// [`MAX_HEARABLE`].
fn offer(reading: Hearable, readings: &mut Vec<Hearable>) {
    let text = reading.text();
    if text.is_empty() || readings.len() >= MAX_HEARABLE {
        return;
    }
    if !readings
        .iter()
        .any(|held| held.text().eq_ignore_ascii_case(&text))
    {
        readings.push(reading);
    }
}

/// The readings one sample utterance stands for: itself, where it names no slot,
/// and otherwise one reading per value the slots it names declare — the words a
/// user saying that utterance would actually say, with the words a VALUE fills
/// in marked as the value's ([`Hearable`]).
///
/// The placeholders are read ONCE, off the utterance the bot author wrote, and
/// each is filled exactly once; text a substitution introduced is never scanned
/// again. So a declared value that itself looks like a placeholder is a word like
/// any other — it fills the slot and nothing re-expands it — and the work this
/// costs is bounded by the utterance's own placeholder count
/// ([`MAX_PLACEHOLDERS`]) however the bot was configured.
///
/// An utterance naming a slot whose type names no values this service can
/// enumerate — a slot with no type at all, or one of a type whose values are
/// whatever words were said — stands for no reading at all: there is nothing to
/// fill its position with.
fn fillings(sample: &str, intent: &crate::state::bot_model::ModelIntent) -> Vec<Hearable> {
    let names = placeholders_in(sample);
    let mut filled: Vec<Hearable> = vec![Hearable::of("")];
    // The placeholders already filled: a name is filled the FIRST time the
    // utterance references it, and a later reference to the same name is left as
    // the word it is written as.
    let mut done: Vec<String> = Vec::new();
    for token in sample.split_whitespace() {
        let fill = marker_in(token).filter(|name| {
            names.iter().any(|held| held.eq_ignore_ascii_case(name))
                && !done.iter().any(|held| held.eq_ignore_ascii_case(name))
        });
        let Some(name) = fill else {
            for reading in filled.iter_mut() {
                reading.push(token, false);
            }
            continue;
        };
        done.push(name.to_string());
        let values: Vec<String> = intent
            .slot(name)
            .map(slot_readings)
            .unwrap_or_default()
            .into_iter()
            .take(MAX_SLOT_FILLS)
            .collect();
        if values.is_empty() {
            return Vec::new();
        }
        let marker = format!("{{{name}}}");
        filled = filled
            .iter()
            .flat_map(|reading| {
                values
                    .iter()
                    .map(|value| {
                        reading.with_fill(name, value, &token.replacen(&marker, value, 1))
                    })
                    .collect::<Vec<Hearable>>()
            })
            .take(MAX_HEARABLE)
            .collect();
    }
    filled
        .into_iter()
        .map(|reading| reading.filled_from(sample))
        .collect()
}

/// The `{SlotName}` a token REFERENCES, or `None` for a token referencing none.
///
/// A placeholder is read wherever the bot author wrote it, so a token that is
/// more than the reference ("{Flavor}-shake") references the slot as a token
/// that is only the reference does — the FIRST reference in the token, one per
/// token, so a token writing two of them ("{Size}{Flavor}") references the first
/// and says the second as the words it is written as.
fn marker_in(token: &str) -> Option<&str> {
    let opening = token.find('{')?;
    let after = &token[opening + 1..];
    let closing = after.find('}')?;
    Some(after[..closing].trim()).filter(|name| !name.is_empty())
}

/// The `{SlotName}` placeholders of ONE sample utterance, in the order the bot
/// author wrote them, at most [`MAX_PLACEHOLDERS`] of them and each name once.
///
/// Read off the utterance itself and never off a rewritten copy of it, which is
/// what makes the expansion above finite whatever a slot type declares. One
/// reference per whitespace-separated token, read by [`marker_in`] — the same
/// reading [`fillings`] fills by, so the two cannot disagree about what the
/// utterance references.
fn placeholders_in(sample: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for token in sample.split_whitespace() {
        let Some(name) = marker_in(token) else {
            continue;
        };
        if !names.iter().any(|held| held.eq_ignore_ascii_case(name)) {
            names.push(name.to_string());
            if names.len() >= MAX_PLACEHOLDERS {
                break;
            }
        }
    }
    names
}

#[cfg(test)]
mod tests {
    //! The recogniser, driven end to end over samples: what a content type
    //! declares, what a locale can hear, and that a signal is heard as what it
    //! carries rather than as whatever happens to be first.

    use super::*;
    use crate::state::bot_model::{
        BotLocaleModel, ModelIntent, ModelSlot, ModelSlotType, ModelSlotTypeValue,
    };

    /// The bot the readings below are heard against: one intent whose sample
    /// utterance names a slot, and a slot type declaring three values.
    fn locale() -> BotLocaleModel {
        BotLocaleModel {
            locale_id: "en_US".to_string(),
            nlu_intent_confidence_threshold: 0.4,
            voice: None,
            intents: vec![ModelIntent {
                name: "OrderShake".to_string(),
                parent_intent_signature: None,
                sample_utterances: vec![
                    "i would like a {Flavor} shake".to_string(),
                    "order a shake".to_string(),
                ],
                slots: vec![ModelSlot {
                    name: "Flavor".to_string(),
                    required: true,
                    prompt_messages: Vec::new(),
                    max_retries: 2,
                    failure_messages: Vec::new(),
                    // One value is elicited for the slot, and the slot's
                    // vocabulary is the bot's own — so it is based on no built-in
                    // type of Amazon's — and nothing here logs a turn.
                    allow_multiple_values: false,
                    slot_type: Some(ModelSlotType {
                        resolution_strategy: "TopResolution".to_string(),
                        values: ["chocolate", "vanilla", "strawberry"]
                            .iter()
                            .map(|value| ModelSlotTypeValue {
                                value: (*value).to_string(),
                                synonyms: Vec::new(),
                            })
                            .collect(),
                    }),
                    built_in_slot_type: None,
                    obfuscated: false,
                    sub_slots: Vec::new(),
                    // The bot configures no code hook at any step of this
                    // dialog: what is under test is what the locale can HEAR.
                    elicitation_code_hook: None,
                    capture_code_hook: None,
                }],
                confirmation: None,
                closing_messages: Vec::new(),
                fulfillment: None,
                dialog_by_code_hook: false,
                initial_response_code_hook: None,
                input_contexts: Vec::new(),
                output_contexts: Vec::new(),
            }],
        }
    }

    /// `text` as a `audio/lpcm; sample-rate=8000; sample-size-bits=16;
    /// channel-count=1; is-big-endian=false` payload — 16-bit little-endian
    /// samples, the layout the member's own example declares.
    fn lpcm(text: &str, rate: u32) -> Vec<u8> {
        // The signal is produced at ANALYSIS_RATE; a payload declaring a whole
        // multiple of it carries the same signal at that rate, which the reader
        // brings back to this one ([`measured_at_analysis_rate`]).
        let repeats = usize::try_from(rate / ANALYSIS_RATE).unwrap_or(1).max(1);
        spoken_words(text, None)
            .expect("the text plans")
            .samples
            .iter()
            .flat_map(|sample| {
                let quantized = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
                std::iter::repeat_n(quantized.to_le_bytes(), repeats).flatten()
            })
            .collect()
    }

    /// `text` spoken in a CALLER's voice, as a `audio/lpcm` payload at
    /// [`ANALYSIS_RATE`]: the same acoustic model, in a voice of its own rather
    /// than the one the readings of the vocabulary are spoken in, which is what
    /// a client holding audio of that sentence sends.
    fn caller(text: &str) -> Vec<u8> {
        let utterance =
            synthesis::plan::plan(text, "text", &synthesis::lexicon::Lexicons::default())
                .expect("the text plans");
        synthesis::render::render(
            &utterance,
            ANALYSIS_RATE,
            synthesis::render::Timbre::for_gender(Some("Female")),
        )
        .iter()
        .flat_map(|sample| {
            let quantized = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
            quantized.to_le_bytes()
        })
        .collect()
    }

    /// `first` and `second` spoken in a caller's voice as two separate
    /// utterances, spliced with silence between them, as an `audio/lpcm`
    /// payload: the audio a client assembles from two synthesis calls, which is
    /// one signal carrying one sentence.
    fn spliced(first: &str, second: &str) -> Vec<u8> {
        let voice = |text: &str| {
            let utterance =
                synthesis::plan::plan(text, "text", &synthesis::lexicon::Lexicons::default())
                    .expect("the text plans");
            synthesis::render::render(
                &utterance,
                ANALYSIS_RATE,
                synthesis::render::Timbre::for_gender(Some("Female")),
            )
        };
        let mut samples = voice(first);
        // A fifth of a second of silence between the two, as a client splicing
        // them leaves behind.
        samples.extend(std::iter::repeat_n(
            0.0f32,
            ANALYSIS_RATE as usize / 5,
        ));
        samples.extend(voice(second));
        samples
            .iter()
            .flat_map(|sample| {
                let quantized = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
                quantized.to_le_bytes()
            })
            .collect()
    }

    /// RULE: what a slot VALUE'S stretch is held against is how the bot's own
    /// words of the same reading were heard — their closeness AND their
    /// unevenness — over as many windows as that stretch is spoken in: a reading
    /// heard evenly admits nothing above the closeness it was heard at, one heard
    /// unevenly admits as much as it is itself uneven, and a stretch of few
    /// windows is admitted more of that unevenness than a long one, since
    /// averaging fewer windows carries more of it.
    #[test]
    fn what_a_value_is_held_against_follows_the_wording_and_the_stretch() {
        // The wording of a reading heard EVENLY: every window of it cost the
        // same, so there is no unevenness for a value to hide in.
        let even = heard_as(&[2.0; 8]).expect("wording that was heard has a reading");
        assert_eq!(
            even,
            (2.0, 0.0),
            "wording heard evenly has no spread, got {even:?}"
        );
        for windows in [1usize, 4, 40] {
            let level = value_level(even, windows);
            assert!(
                (level - 2.0).abs() < 1e-5,
                "case {windows} windows: a value of a reading heard evenly is held against \
                 that closeness itself, expected 2.0, got {level}"
            );
        }

        // The same closeness, heard UNEVENLY: half the windows at each end of a
        // span around it.
        let uneven = heard_as(&[1.0, 3.0, 1.0, 3.0, 1.0, 3.0, 1.0, 3.0])
            .expect("wording that was heard has a reading");
        assert!(
            (uneven.0 - 2.0).abs() < 1e-5 && (uneven.1 - 1.0).abs() < 1e-5,
            "the same middle with a spread of one: got {uneven:?}"
        );
        // (case, the windows the value's stretch is spoken in)
        //
        // The rows differ along the length of the stretch, which is what decides
        // how much of the wording's unevenness averaging it carries.
        let rows: [(&str, usize); 4] = [
            ("a one-window stretch", 1),
            ("a short word", 4),
            ("a longer word", 25),
            ("a stretch as long as a phrase", 100),
        ];
        let mut narrowing = f32::MAX;
        for (case, windows) in rows {
            let level = value_level(uneven, windows);
            assert!(
                level > uneven.0,
                "case {case:?}: an unevenly heard wording admits a value above its own \
                 middle, expected more than {}, got {level}",
                uneven.0
            );
            assert!(
                level < narrowing,
                "case {case:?}: a longer stretch is admitted less of the wording's \
                 unevenness than a shorter one, expected less than {narrowing}, got {level}"
            );
            narrowing = level;
            // Nothing a reading was heard evenly at is admitted here: the level
            // is the wording's own middle plus a share of ITS unevenness.
            assert!(
                level <= uneven.0 + FILL_AGREEMENT * uneven.1,
                "case {case:?}: no stretch is admitted more than the whole of the \
                 wording's unevenness, got {level}"
            );
        }

        // A reading with no wording of the bot's own around the value leaves
        // nothing to hold it against at all.
        assert_eq!(
            heard_as(&[]),
            None,
            "a reading with no wording of its own is held against nothing"
        );
    }

    /// RULE (the same one, where the slot's type declares ONE value and so offers
    /// no other value to tell it from): the value, said, is heard with it, and a
    /// word that is not it leaves the slot's words unheard — a one-value type
    /// does not turn every answer into its one value.
    #[test]
    fn the_rule_holds_for_a_slot_type_declaring_one_value() {
        let pcm = request_audio("audio/lpcm").expect("lpcm declares an encoding");
        let mut model = locale();
        let slot_type = model.intents[0].slots[0]
            .slot_type
            .as_mut()
            .expect("the fixture's slot declares a type");
        slot_type.values = vec![ModelSlotTypeValue {
            value: "strawberry".to_string(),
            synonyms: Vec::new(),
        }];

        // (case, the words the caller speaks, what the locale hears in them)
        let rows: [(&str, &str, &str); 3] = [
            (
                "the one value the type declares, said in the utterance",
                "i would like a strawberry shake",
                "i would like a strawberry shake",
            ),
            (
                "a word that is not it",
                "i would like a pickle shake",
                "i would like a shake",
            ),
            (
                "the one value, said on its own",
                "strawberry",
                "strawberry",
            ),
        ];

        for (case, said, expected) in rows {
            let actual = heard(&caller(said), pcm, &model)
                .unwrap_or_else(|error| panic!("case {case:?}: PCM is read, got {error:?}"));
            let transcript = actual.as_ref().map(|heard| heard.transcript.as_str());
            assert_eq!(
                transcript,
                Some(expected),
                "case {case:?}: expected {expected:?}, got {transcript:?}"
            );
        }

        // A word that is not the value, said ON ITS OWN: there is no other value
        // of the type to tell it from, so what decides is whether the value
        // itself was heard closely at all — it was not, so whatever else the
        // locale hears in those words, the type's one value is not part of it.
        let alone = heard(&caller("pickle"), pcm, &model).expect("PCM is read");
        let transcript = alone
            .map(|heard| heard.transcript)
            .unwrap_or_default()
            .to_lowercase();
        assert!(
            !transcript.contains("strawberry"),
            "a word that is not the type's one value is not that value: expected no \
             \"strawberry\" in what was heard, got {transcript:?}"
        );
    }

    /// RULE (the same one, over a slot whose type AMAZON supplies and that sits
    /// at the END of the utterance): a value of the type, said, is heard with it,
    /// and a word the type can read nowhere leaves the slot's words unheard.
    #[test]
    fn the_rule_holds_for_a_built_in_type_and_a_slot_said_last() {
        let pcm = request_audio("audio/lpcm").expect("lpcm declares an encoding");
        // The fixture's slot, named at the end of its intent's sample utterance,
        // typed by one of the built-in types Amazon Lex supplies (`AMAZON.Time`,
        // whose values are this service's own catalogue for it,
        // `crate::state::built_in_slot_types::hearable_values`).
        let mut model = locale();
        model.intents[0].sample_utterances = vec![
            "book a table at {Pickup}".to_string(),
            "book a table".to_string(),
        ];
        model.intents[0].slots[0].name = "Pickup".to_string();
        model.intents[0].slots[0].slot_type = None;
        model.intents[0].slots[0].built_in_slot_type = Some("AMAZON.Time".to_string());

        // (case, the words the caller speaks, what the locale hears in them)
        let rows: [(&str, &str, &str); 3] = [
            (
                "a value of the built-in type, said",
                "book a table at noon",
                "book a table at noon",
            ),
            (
                "another value of the same type",
                "book a table at midnight",
                "book a table at midnight",
            ),
            (
                "a word the type can read nowhere",
                "book a table at pickle",
                "book a table at",
            ),
        ];

        for (case, said, expected) in rows {
            let actual = heard(&caller(said), pcm, &model)
                .unwrap_or_else(|error| panic!("case {case:?}: PCM is read, got {error:?}"));
            let transcript = actual.as_ref().map(|heard| heard.transcript.as_str());
            assert_eq!(
                transcript,
                Some(expected),
                "case {case:?}: expected {expected:?}, got {transcript:?}"
            );
        }
    }

    /// RULE: a slot value is part of what was heard only where the signal
    /// carries that value — a caller who said a word the slot's type declares
    /// nowhere said no value of it, so the words of the slot are heard as
    /// nothing and the bot's own wording around them stands; a value that WAS
    /// said is heard with it.
    #[test]
    fn a_word_outside_a_slot_types_values_is_heard_as_no_value() {
        let locale = locale();
        let pcm = request_audio("audio/lpcm").expect("lpcm declares an encoding");
        // (case, the words the caller speaks, what the locale hears in them)
        //
        // The rows span what the rule generalises over: which declared value was
        // said, which word outside the type's values was said instead, whether
        // the caller's audio is one utterance or two spliced together, and an
        // utterance with no slot in it at all.
        let rows: [(&str, Vec<u8>, Option<&str>); 11] = [
            (
                "a declared value, said",
                caller("i would like a strawberry shake"),
                Some("i would like a strawberry shake"),
            ),
            (
                "another declared value of the same type",
                caller("i would like a vanilla shake"),
                Some("i would like a vanilla shake"),
            ),
            (
                "the third one",
                caller("i would like a chocolate shake"),
                Some("i would like a chocolate shake"),
            ),
            (
                "a word the slot type declares nowhere",
                caller("i would like a pickle shake"),
                Some("i would like a shake"),
            ),
            (
                "another word outside the type's values",
                caller("i would like a cardboard shake"),
                Some("i would like a shake"),
            ),
            (
                "a third one, of another shape again",
                caller("i would like a telephone shake"),
                Some("i would like a shake"),
            ),
            (
                // The audio a client assembles from two synthesis calls, the
                // slot's word falling in the second of them.
                "a declared value in audio spliced from two utterances",
                spliced("i would like a", "vanilla shake"),
                Some("i would like a vanilla shake"),
            ),
            (
                "another declared value, spliced the same way",
                spliced("i would like a", "chocolate shake"),
                Some("i would like a chocolate shake"),
            ),
            (
                "a word outside the values, spliced the same way",
                spliced("i would like a", "pickle shake"),
                Some("i would like a shake"),
            ),
            (
                // A value said ON ITS OWN, as the answer to the slot's prompt:
                // the whole of the reading is the value.
                "a declared value said on its own",
                caller("strawberry"),
                Some("strawberry"),
            ),
            (
                // The utterance that names no slot has no value to hear, so
                // every word of it is the bot's own wording.
                "the utterance that names no slot at all",
                caller("order a shake"),
                Some("order a shake"),
            ),
        ];

        for (case, payload, expected) in rows {
            let actual = heard(&payload, pcm, &locale)
                .unwrap_or_else(|error| panic!("case {case:?}: PCM is read, got {error:?}"));
            let transcript = actual.as_ref().map(|heard| heard.transcript.as_str());
            assert_eq!(
                transcript, expected,
                "case {case:?}: expected {expected:?}, got {transcript:?}"
            );
        }

        // A word outside the values said ON ITS OWN, as the answer to the slot's
        // prompt: it is no nearer one value of the type than another, so
        // whatever else the locale hears in it, no value of the slot is part of
        // it — the dialog then has nothing for the slot and asks again.
        let alone = heard(&caller("pickle"), pcm, &locale).expect("PCM is read");
        let transcript = alone
            .map(|heard| heard.transcript)
            .unwrap_or_default()
            .to_lowercase();
        for value in ["chocolate", "vanilla", "strawberry"] {
            assert!(
                !transcript.contains(value),
                "a word outside the values is no value of the slot type: expected no \
                 {value:?} in what was heard, got {transcript:?}"
            );
        }
    }

    /// RULE: the prefix of `requestContentType` names the encoding and its
    /// parameters give the layout, with the member's own example defaulted where
    /// a parameter is absent.
    #[test]
    fn the_content_type_declares_the_layout() {
        // (case, requestContentType, the encoding owed)
        let rows: [(&str, &str, Option<RequestAudio>); 8] = [
            (
                "the lpcm example the member lists",
                "audio/lpcm; sample-rate=8000; sample-size-bits=16; channel-count=1; \
                 is-big-endian=false",
                Some(RequestAudio::LinearPcm(LinearPcm {
                    sample_rate: 8000,
                    sample_size_bits: 16,
                    channel_count: 1,
                    big_endian: false,
                })),
            ),
            (
                "lpcm with no parameters at all",
                "audio/lpcm",
                Some(RequestAudio::LinearPcm(LinearPcm {
                    sample_rate: 8000,
                    sample_size_bits: 16,
                    channel_count: 1,
                    big_endian: false,
                })),
            ),
            (
                "the l16 spelling, whose parameters are rate and channels",
                "audio/l16; rate=16000; channels=1",
                Some(RequestAudio::LinearPcm(LinearPcm {
                    sample_rate: 16000,
                    sample_size_bits: 16,
                    channel_count: 1,
                    big_endian: false,
                })),
            ),
            (
                "the x-l16 spelling, at two channels",
                "audio/x-l16; sample-rate=16000; channel-count=2",
                Some(RequestAudio::LinearPcm(LinearPcm {
                    sample_rate: 16000,
                    sample_size_bits: 16,
                    channel_count: 2,
                    big_endian: false,
                })),
            ),
            (
                "a big-endian stream, which says so",
                "audio/lpcm; sample-rate=8000; sample-size-bits=16; channel-count=1; \
                 is-big-endian=true",
                Some(RequestAudio::LinearPcm(LinearPcm {
                    sample_rate: 8000,
                    sample_size_bits: 16,
                    channel_count: 1,
                    big_endian: true,
                })),
            ),
            (
                "the Opus one the member lists",
                "audio/x-cbr-opus-with-preamble;preamble-size=0;bit-rate=256000;\
                 frame-size-milliseconds=4",
                Some(RequestAudio::Opus),
            ),
            ("the text value, which declares no audio", "text/plain; charset=utf-8", None),
            ("an audio value the member does not list", "audio/mpeg", None),
        ];

        for (case, content_type, expected) in rows {
            let actual = request_audio(content_type);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: what a locale can hear is what it was built with — every sample
    /// utterance with each declared slot value filled in, and each of those
    /// values on its own.
    #[test]
    fn a_locale_hears_the_vocabulary_it_was_built_with() {
        let readings: Vec<String> = hearable(&locale())
            .iter()
            .map(Hearable::text)
            .collect();
        for expected in [
            "i would like a chocolate shake",
            "i would like a vanilla shake",
            "i would like a strawberry shake",
            "order a shake",
            "chocolate",
            "vanilla",
            "strawberry",
        ] {
            assert!(
                readings.iter().any(|reading| reading == expected),
                "expected {expected:?} among the readings, got {readings:?}"
            );
        }
        assert!(
            !readings.iter().any(|reading| reading.contains('{')),
            "no reading keeps a slot placeholder, got {readings:?}"
        );
    }

    /// RULE: the transcript is computed from the samples — a payload carrying
    /// one of the readings the locale can hear is heard as THAT reading, across
    /// the declared rates and the whole-utterance and single-value cases, and a
    /// payload carrying no speech is heard as nothing.
    #[test]
    fn the_audio_is_heard_as_what_it_carries() {
        let locale = locale();
        // (case, the words the payload carries, the declared rate)
        let rows: [(&str, &str, u32); 5] = [
            ("a whole utterance", "i would like a strawberry shake", 8000),
            ("another value of the same utterance", "i would like a vanilla shake", 8000),
            ("the utterance that names no slot", "order a shake", 8000),
            ("a one-word answer to a slot prompt", "chocolate", 8000),
            ("the same words at the 16 kHz rate", "order a shake", 16000),
        ];

        for (case, words, rate) in rows {
            let payload = lpcm(words, rate);
            let audio = request_audio(&format!(
                "audio/lpcm; sample-rate={rate}; sample-size-bits=16; channel-count=1; \
                 is-big-endian=false"
            ))
            .expect("the content type declares an encoding");
            let actual = heard(&payload, audio, &locale)
                .unwrap_or_else(|error| panic!("case {case:?}: PCM is read, got {error:?}"));
            assert_eq!(
                actual.as_ref().map(|heard| heard.transcript.as_str()),
                Some(words),
                "case {case:?}: expected {words:?}, got {actual:?}"
            );
            let confidence = actual.map(|heard| heard.confidence).unwrap_or_default();
            assert!(
                (0.0..=1.0).contains(&confidence),
                "case {case:?}: the confidence must be between 0.00 and 1.00, got {confidence}"
            );
        }

        // A signal that was READ and carries no utterance is heard as nothing.
        let silence = vec![0u8; 8000];
        let pcm = request_audio("audio/lpcm").expect("lpcm declares an encoding");
        for (case, payload) in [
            ("silence", silence.as_slice()),
            ("an empty payload", &[][..]),
            ("a payload shorter than one window", &[7u8; 16][..]),
        ] {
            let actual = heard(payload, pcm, &locale)
                .unwrap_or_else(|error| panic!("case {case:?}: PCM is read, got {error:?}"));
            assert!(
                actual.is_none(),
                "case {case:?}: expected nothing to be heard, got {actual:?}"
            );
        }
    }

    /// RULE: audio in a form no samples can be read out of is NOT heard as
    /// silence — it is answered as audio this emulator does not read, so a
    /// caller can tell "nothing was said" from "this encoding is not served".
    #[test]
    fn audio_no_samples_can_be_read_out_of_is_its_own_answer() {
        let locale = locale();
        // (case, the declared requestContentType)
        //
        // The two forms `request_audio` admits and the reader does not: the
        // Opus encoding, whose frames are a codec's and not a layout's, and a
        // PCM sample size none of the listed spellings carries.
        let rows: [(&str, &str); 3] = [
            (
                "the Opus encoding the member lists",
                "audio/x-cbr-opus-with-preamble;preamble-size=0;bit-rate=256000;\
                 frame-size-milliseconds=4",
            ),
            (
                "a 24-bit PCM sample size",
                "audio/lpcm; sample-rate=8000; sample-size-bits=24; channel-count=1",
            ),
            (
                "a 32-bit PCM sample size",
                "audio/l16; rate=16000; channels=1; sample-size-bits=32",
            ),
        ];

        for (case, content_type) in rows {
            let audio =
                request_audio(content_type).expect("the content type declares an encoding");
            let answer = heard(&[1u8, 2, 3, 4], audio, &locale);
            let Err(unreadable) = answer else {
                panic!("case {case:?}: expected audio no samples are read out of, got {answer:?}");
            };
            let message = unreadable.message();
            assert!(
                message.contains("audio/lpcm"),
                "case {case:?}: the refusal names the encodings that ARE read, got {message:?}"
            );
        }
    }

    /// RULE: the placeholders of a sample utterance are read off the utterance
    /// the bot author wrote and each is filled exactly once, so a declared value
    /// that itself looks like a placeholder is just a word: the expansion is
    /// finite whatever a slot type declares.
    #[test]
    fn a_slot_value_that_looks_like_a_placeholder_is_just_a_word() {
        // (case, the values the slot type declares, a reading that must be
        //  offered)
        let rows: [(&str, [&str; 2], &str); 3] = [
            (
                "a value that re-introduces the slot's own placeholder",
                ["{Flavor}", "chocolate"],
                "i would like a {Flavor} shake",
            ),
            (
                "a value that would grow the text on every pass",
                ["big {Flavor}", "vanilla"],
                "i would like a big {Flavor} shake",
            ),
            (
                "a value naming another slot's placeholder",
                ["{Size}", "strawberry"],
                "i would like a {Size} shake",
            ),
        ];

        for (case, values, expected) in rows {
            let mut model = locale();
            let slot_type = model.intents[0].slots[0]
                .slot_type
                .as_mut()
                .expect("the fixture's slot declares a type");
            slot_type.values = values
                .iter()
                .map(|value| ModelSlotTypeValue {
                    value: (*value).to_string(),
                    synonyms: Vec::new(),
                })
                .collect();
            // The expansion TERMINATES: a value carrying a brace fills the slot
            // once and is never re-scanned.
            let readings: Vec<String> = hearable(&model).iter().map(Hearable::text).collect();
            assert!(
                readings.iter().any(|reading| reading == expected),
                "case {case:?}: expected {expected:?} among the readings, got {readings:?}"
            );
            assert!(
                readings.len() <= MAX_HEARABLE,
                "case {case:?}: the vocabulary stays bounded, got {}",
                readings.len()
            );
        }
    }

    /// RULE: the placeholders of one sample utterance are its own, read once,
    /// each name once, and at most [`MAX_PLACEHOLDERS`] of them.
    #[test]
    fn the_placeholders_of_an_utterance_are_read_off_the_utterance() {
        // (case, the sample utterance, the placeholder names owed)
        let rows: [(&str, &str, Vec<&str>); 6] = [
            ("an utterance naming no slot", "order a shake", vec![]),
            (
                "one slot",
                "i would like a {Flavor} shake",
                vec!["Flavor"],
            ),
            (
                "two slots, in the order they are written",
                "a {Size} {Flavor} shake",
                vec!["Size", "Flavor"],
            ),
            (
                "the same slot twice, which is one name",
                "{Flavor} or {Flavor}",
                vec!["Flavor"],
            ),
            (
                "an unclosed brace, which names nothing",
                "a {Flavor shake",
                vec![],
            ),
            (
                "more placeholders than are filled",
                "{A} {B} {C} {D} {E} {F}",
                vec!["A", "B", "C", "D"],
            ),
        ];

        for (case, sample, expected) in rows {
            let actual = placeholders_in(sample);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
