// SPDX-License-Identifier: CC0-1.0

//! The SUBTITLE files a job that asked for them serves: the captions of the speech its
//! media carried, in each format the request named.
//!
//! THE RULE: `Subtitles` "generate[s] subtitles for your media file with your transcription
//! request ... you can specify either WebVTT or SubRip (or both) as your output format",
//! and "if you select both WebVTT (`vtt`) and SubRip (`srt`) formats, two output files are
//! generated" (`smithy_query(query="shape", shape="Subtitles")`), each placed beside the
//! transcript and reported in `SubtitlesOutput$SubtitleFileUris`. A subtitle file is the
//! same speech as the transcript, cut into CUES: a stretch of audio, the words spoken over
//! it, and — for SubRip — the sequence number of that cue, counted from
//! `Subtitles$OutputStartIndex`. So the text of the cues of a file reads as the transcript
//! does — the sentence an utterance is, closed with the mark that ends one
//! ([`SENTENCE_PUNCTUATION`]) — and their times are the times of the transcript's own
//! items, because both are written from one word stream ([`super::transcript_results`]).
//!
//! WHERE A CUE ENDS: captions are read while the speech plays, so a cue covers one stretch
//! of speech and not the whole recording. One ends where the SPEECH does — at the end of an
//! utterance, and at a pause inside one long enough to be the end of a sentence
//! ([`CUE_PAUSE_MS`]) — and never runs past the length or the duration a caption is read in
//! ([`CUE_CHARACTERS`], [`CUE_MS`]). Those three bounds are CHOSEN: Amazon Transcribe
//! publishes no cue length, and they are what makes a recording of several sentences
//! several captions rather than one wall of text.

use super::*;

/// How long a pause inside an utterance ends a cue, in milliseconds.
///
/// CHOSEN: the silence between two sentences of read speech is several times the silence
/// between two words of one sentence, so a gap of this length is where one caption ends and
/// the next begins.
pub const CUE_PAUSE_MS: u64 = 250;

/// The most characters of transcript one cue carries.
///
/// CHOSEN at the width two lines of a caption track are read at.
pub const CUE_CHARACTERS: usize = 74;

/// The longest stretch of audio one cue covers, in milliseconds.
///
/// CHOSEN: a caption that stays on screen longer than this is one nobody reads as speech.
pub const CUE_MS: u64 = 7_000;

/// One caption: the stretch of audio it covers and the words spoken over it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubtitleCue {
    /// When the cue begins, in milliseconds from the start of the media.
    pub start_ms: u64,
    /// When it ends.
    pub end_ms: u64,
    /// The words spoken over it, as the transcript writes them.
    pub text: String,
}

/// The cues of `speech`, in audio order — empty for speech holding no word.
pub fn subtitle_cues(speech: &[SpokenUtterance]) -> Vec<SubtitleCue> {
    let mut cues: Vec<SubtitleCue> = Vec::new();
    for utterance in speech {
        // An utterance is a stretch of speech of its own, so a cue never spans two of
        // them.
        let mut open: Option<SubtitleCue> = None;
        let mut previous_end: Option<u64> = None;
        let last_word = utterance.words.len().saturating_sub(1);
        for (position, word) in utterance.words.iter().enumerate() {
            // The mark that closes the sentence is written into the cue the LAST word of
            // the utterance falls in, so the room it takes is counted against that cue.
            let closing = if position == last_word {
                SENTENCE_PUNCTUATION.chars().count()
            } else {
                0
            };
            let broken = open.as_ref().is_some_and(|cue| {
                previous_end.is_some_and(|end| word.start_ms.saturating_sub(end) >= CUE_PAUSE_MS)
                    || cue.text.chars().count() + 1 + word.text.chars().count() + closing
                        > CUE_CHARACTERS
                    || word.end_ms.saturating_sub(cue.start_ms) > CUE_MS
            });
            if broken {
                cues.extend(open.take());
            }
            match open.as_mut() {
                Some(cue) => {
                    cue.text.push(' ');
                    cue.text.push_str(&word.text);
                    cue.end_ms = word.end_ms;
                }
                None => {
                    open = Some(SubtitleCue {
                        start_ms: word.start_ms,
                        end_ms: word.end_ms,
                        text: word.text.clone(),
                    });
                }
            }
            previous_end = Some(word.end_ms);
        }
        // The captions read as the transcript does, so the utterance's last caption closes
        // the sentence the utterance is, exactly as the transcript document closes it
        // ([`super::transcript_results`]).
        if let Some(cue) = open.as_mut() {
            cue.text.push_str(SENTENCE_PUNCTUATION);
        }
        cues.extend(open);
    }
    cues
}

/// The SubRip (`srt`) file of `cues`, numbered from `start_index`.
///
/// "`<index>`, `<start> --> <end>` with a comma before the milliseconds, the text, a blank
/// line" is the SubRip format; `Subtitles$OutputStartIndex` is "the starting value that is
/// assigned to the first subtitle segment", which this counts from.
pub fn subrip_document(cues: &[SubtitleCue], start_index: i64) -> String {
    let mut document = String::new();
    for (offset, cue) in cues.iter().enumerate() {
        let index = start_index.saturating_add(i64::try_from(offset).unwrap_or(i64::MAX));
        document.push_str(&format!(
            "{index}\n{} --> {}\n{}\n\n",
            timestamp(cue.start_ms, ','),
            timestamp(cue.end_ms, ','),
            cue.text
        ));
    }
    document
}

/// The WebVTT (`vtt`) file of `cues`, numbered from `start_index`.
///
/// A WebVTT file opens with its own signature line and then carries the same cues, timed
/// with a dot before the milliseconds, each with the cue identifier the start index counts.
pub fn webvtt_document(cues: &[SubtitleCue], start_index: i64) -> String {
    let mut document = format!("{WEBVTT_SIGNATURE}\n\n");
    for (offset, cue) in cues.iter().enumerate() {
        let index = start_index.saturating_add(i64::try_from(offset).unwrap_or(i64::MAX));
        document.push_str(&format!(
            "{index}\n{} --> {}\n{}\n\n",
            timestamp(cue.start_ms, '.'),
            timestamp(cue.end_ms, '.'),
            cue.text
        ));
    }
    document
}

/// `milliseconds` as a cue timestamp: `HH:MM:SS` with `separator` before the three digits
/// of milliseconds — a comma for SubRip, a dot for WebVTT.
fn timestamp(milliseconds: u64, separator: char) -> String {
    let (seconds, millis) = (milliseconds / 1_000, milliseconds % 1_000);
    let (minutes, seconds) = (seconds / 60, seconds % 60);
    let (hours, minutes) = (minutes / 60, minutes % 60);
    format!("{hours:02}:{minutes:02}:{seconds:02}{separator}{millis:03}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One utterance beginning at `start_ms` whose words are `words`, each spoken for
    /// 300 ms with `gap_ms` of silence behind it.
    fn utterance(start_ms: u64, words: &[&str], gap_ms: u64) -> SpokenUtterance {
        let mut at = start_ms;
        let words = words
            .iter()
            .map(|text| {
                let word = SpokenWord {
                    text: (*text).to_string(),
                    start_ms: at,
                    end_ms: at + 300,
                };
                at += 300 + gap_ms;
                word
            })
            .collect();
        SpokenUtterance {
            start_ms,
            language: Some("en-US".to_string()),
            voice: None,
            words,
        }
    }

    /// RULE: the speech is cut into cues at the ends of its stretches and at the pauses
    /// inside them, so a recording of several sentences carries several captions whose text
    /// reads as the transcript does.
    #[test]
    fn the_speech_is_cut_into_one_cue_per_stretch_of_speech() {
        let speech = vec![
            utterance(0, &["the", "kite", "drifted"], 50),
            utterance(4_000, &["the", "harbor", "was", "quiet"], 50),
        ];
        let cues = subtitle_cues(&speech);
        let texts: Vec<&str> = cues.iter().map(|cue| cue.text.as_str()).collect();
        assert_eq!(
            texts,
            vec!["the kite drifted.", "the harbor was quiet."],
            "expected one cue per stretch of speech, got {texts:?}"
        );
        let transcript = transcript_results(&speech, &TranscriptRendering::default());
        assert_eq!(
            Some(texts.join(" ").as_str()),
            transcript["transcripts"][0]["transcript"].as_str(),
            "the cues read as the transcript does, got {transcript}"
        );
        assert_eq!(
            (cues[0].start_ms, cues[1].start_ms),
            (0, 4_000),
            "expected each cue timed by the audio it covers, got {cues:?}"
        );
    }

    /// RULE: a pause inside one stretch of speech ends a cue too, so sentences spoken in
    /// one utterance are captioned one by one.
    #[test]
    fn a_pause_inside_a_stretch_of_speech_ends_a_cue() {
        let mut speech = utterance(0, &["one", "sentence"], 50);
        // A second sentence, behind a pause of the length one is read with.
        let sentence_pause = CUE_PAUSE_MS + 100;
        let mut at = speech.words[1].end_ms + sentence_pause;
        for text in ["then", "another"] {
            speech.words.push(SpokenWord {
                text: text.to_string(),
                start_ms: at,
                end_ms: at + 300,
            });
            at += 350;
        }
        let cues = subtitle_cues(::std::slice::from_ref(&speech));
        let texts: Vec<&str> = cues.iter().map(|cue| cue.text.as_str()).collect();
        assert_eq!(
            texts,
            // One utterance, so one sentence: the mark closes its LAST caption.
            vec!["one sentence", "then another."],
            "expected the pause to end the cue, got {texts:?}"
        );
    }

    /// RULE: a cue never runs past the length a caption is read at, so a long stretch of
    /// speech with no pause in it is still several captions.
    #[test]
    fn a_cue_never_runs_past_the_length_a_caption_is_read_at() {
        let words: Vec<&str> = ::std::iter::repeat_n("transcription", 24).collect();
        let cues = subtitle_cues(&[utterance(0, &words, 20)]);
        assert!(
            cues.len() > 1,
            "expected a long stretch to be cut into several cues, got {cues:?}"
        );
        for (index, cue) in cues.iter().enumerate() {
            assert!(
                cue.text.chars().count() <= CUE_CHARACTERS,
                "cue {index}: expected at most {CUE_CHARACTERS} characters, got {:?}",
                cue.text
            );
            assert!(
                cue.end_ms - cue.start_ms <= CUE_MS,
                "cue {index}: expected at most {CUE_MS} ms, got {cue:?}"
            );
        }
    }

    /// RULE: each format writes those same cues its own way — SubRip numbers them from the
    /// start index the request asked for and times them with a comma, WebVTT opens with its
    /// signature and times them with a dot.
    #[test]
    fn each_format_writes_the_same_cues_its_own_way() {
        let cues = subtitle_cues(&[utterance(1_500, &["the", "kite"], 50)]);
        for (case, start_index, expected_first) in
            [("the default start index", 0, "0"), ("counted from one", 1, "1")]
        {
            let srt = subrip_document(&cues, start_index);
            assert_eq!(
                srt,
                format!("{expected_first}\n00:00:01,500 --> 00:00:02,150\nthe kite.\n\n"),
                "case {case:?}: unexpected SubRip file {srt:?}"
            );
            let vtt = webvtt_document(&cues, start_index);
            assert!(
                vtt.starts_with(&format!("{WEBVTT_SIGNATURE}\n\n")),
                "case {case:?}: a WebVTT file opens with its signature, got {vtt:?}"
            );
            assert!(
                vtt.contains("00:00:01.500 --> 00:00:02.150"),
                "case {case:?}: expected WebVTT times, got {vtt:?}"
            );
        }
    }
}
