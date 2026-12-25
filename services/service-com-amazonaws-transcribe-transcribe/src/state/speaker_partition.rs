// SPDX-License-Identifier: CC0-1.0

//! Who speaks which stretch of a recording: the partition a job that asked for SPEAKER
//! LABELS reports over the speech its media carried.
//!
//! THE RULE: `Settings$ShowSpeakerLabels` "enables speaker partitioning (diarization) in
//! your transcription output. Speaker partitioning labels the speech from individual
//! speakers in your media file", bounded by `Settings$MaxSpeakerLabels`, "the maximum
//! number of speakers you want to partition in your media" (`smithy_query(query="shape",
//! shape="Settings")`). So a job that asked for it reports WHICH SPEAKER each stretch of
//! speech belongs to, and a job that did not asks nothing to be partitioned and reports no
//! partition at all.
//!
//! WHERE THE SPEAKERS COME FROM: the media's own speech. Each utterance of a recording
//! names the voice that spoke it ([`::service_common::spoken_audio::SpokenSpeech`]), and
//! two utterances naming different voices are two speakers however the recording was
//! assembled — a stream spliced together from two voices is two speakers, and one voice
//! reading a whole recording is one. Speech that names no voice says nothing to tell its
//! speakers apart, so all of it is the one speaker the recording holds rather than an
//! invented several.
//!
//! WHAT A LABEL IS: `spk_0`, `spk_1`, ... in the order the speakers are first heard, which
//! is the form a transcript document spells them in (recorded behaviour: the document's
//! schema is not modelled). A recording holding more voices than the request allowed
//! speakers to be partitioned into cannot report more than it was asked for, so the voices
//! past that ceiling take the last label: the partition then has exactly as many speakers
//! as the request allowed.

use super::*;

/// How a transcript document spells one speaker of a partition.
fn speaker_label(index: usize) -> String {
    format!("spk_{index}")
}

/// The speaker partition over `speech`: one label per utterance, in audio order, and how
/// many speakers it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeakerPartition {
    /// The label of each utterance of the speech, in audio order.
    labels: Vec<String>,
    /// How many distinct speakers those labels name.
    speakers: usize,
}

impl SpeakerPartition {
    /// The partition a job allowing at most `max_speakers` reports over `speech` — the
    /// voices the recording names, in the order they are first heard.
    ///
    /// `max_speakers` is `Settings$MaxSpeakerLabels` (`@range(min: 2, max: 30)`), the
    /// ceiling the request put on how many speakers the media is partitioned into; a
    /// request that named none is partitioned into as many speakers as its media holds
    /// voices.
    pub fn of(speech: &[SpokenUtterance], max_speakers: Option<i32>) -> Self {
        let ceiling = max_speakers
            .and_then(|max| usize::try_from(max).ok())
            .filter(|max| *max > 0);
        let mut heard: Vec<Option<&str>> = Vec::new();
        let mut labels = Vec::with_capacity(speech.len());
        for utterance in speech {
            let voice = utterance.voice.as_deref();
            let index = match heard.iter().position(|known| *known == voice) {
                Some(index) => index,
                None => {
                    // A voice past the ceiling the request allowed takes the last label:
                    // the partition reports as many speakers as it was asked for and no
                    // more.
                    if ceiling.is_some_and(|ceiling| heard.len() >= ceiling) {
                        heard.len() - 1
                    } else {
                        heard.push(voice);
                        heard.len() - 1
                    }
                }
            };
            labels.push(speaker_label(index));
        }
        Self {
            speakers: heard.len(),
            labels,
        }
    }

    /// The label of the utterance at `index` of the speech this partition was taken over.
    pub fn label_of(&self, index: usize) -> Option<&str> {
        self.labels.get(index).map(String::as_str)
    }

    /// How many speakers this partition holds — `results.speaker_labels.speakers`.
    pub fn speakers(&self) -> usize {
        self.speakers
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One utterance spoken by `voice`, holding one word at `start_ms`.
    fn utterance(voice: Option<&str>, start_ms: u64) -> SpokenUtterance {
        SpokenUtterance {
            start_ms,
            language: Some("en-US".to_string()),
            voice: voice.map(str::to_string),
            words: vec![SpokenWord {
                text: "word".to_string(),
                start_ms,
                end_ms: start_ms + 300,
            }],
        }
    }

    /// RULE: the speakers of a recording are the voices its speech names, labelled in the
    /// order they are first heard, and never more than the request allowed.
    ///
    /// The rows differ along what the rule generalises over: how many voices the recording
    /// holds, how often they alternate, whether the speech names a voice at all, and what
    /// ceiling the request put on the partition.
    #[test]
    fn the_speakers_are_the_voices_the_recording_names() {
        /// case, the voice of each utterance, `MaxSpeakerLabels`, the labels, the count.
        type Row<'a> = (&'a str, &'a [Option<&'a str>], Option<i32>, &'a [&'a str], usize);
        let rows: &[Row<'_>] = &[
            (
                "one voice reading the whole recording",
                &[Some("Joanna"), Some("Joanna")],
                Some(2),
                &["spk_0", "spk_0"],
                1,
            ),
            (
                "two voices spliced once",
                &[Some("Joanna"), Some("Joanna"), Some("Matthew")],
                Some(2),
                &["spk_0", "spk_0", "spk_1"],
                2,
            ),
            (
                "two voices alternating",
                &[Some("Joanna"), Some("Matthew"), Some("Joanna")],
                Some(2),
                &["spk_0", "spk_1", "spk_0"],
                2,
            ),
            (
                "three voices with no ceiling",
                &[Some("A"), Some("B"), Some("C")],
                None,
                &["spk_0", "spk_1", "spk_2"],
                3,
            ),
            (
                "more voices than the request allowed",
                &[Some("A"), Some("B"), Some("C")],
                Some(2),
                &["spk_0", "spk_1", "spk_1"],
                2,
            ),
            (
                "speech that names no voice",
                &[None, None],
                Some(2),
                &["spk_0", "spk_0"],
                1,
            ),
            ("no speech at all", &[], Some(2), &[], 0),
        ];
        for (case, voices, max_speakers, expected, speakers) in rows {
            let speech: Vec<SpokenUtterance> = voices
                .iter()
                .enumerate()
                .map(|(index, voice)| utterance(*voice, index as u64 * 1_000))
                .collect();
            let partition = SpeakerPartition::of(&speech, *max_speakers);
            let labels: Vec<&str> = (0..speech.len())
                .filter_map(|index| partition.label_of(index))
                .collect();
            assert_eq!(
                labels, *expected,
                "case {case:?}: expected {expected:?}, got {labels:?}"
            );
            assert_eq!(
                partition.speakers(),
                *speakers,
                "case {case:?}: expected {speakers} speaker(s), got {}",
                partition.speakers()
            );
        }
    }
}
