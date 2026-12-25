// SPDX-License-Identifier: CC0-1.0

//! What a job's RECOGNITION can produce: the word set a transcript is drawn from, and
//! the speech of a recording that survives being recognised against it.
//!
//! THE RULE: transcribing is RECOGNISING, so the words a job's transcript carries are the
//! words its recogniser holds for the language that job transcribes — the BASE word set of
//! that language, EXTENDED by the terms of a custom vocabulary the job applies.
//! `Settings$VocabularyName` is "The name of the custom vocabulary you want to use in your
//! transcription job request" and the terms of one are "all desired terms" a create listed
//! or uploaded, in ONE language, since "a custom vocabulary can only be used to transcribe
//! files in the same language as the custom vocabulary" (`smithy_query(query="doc",
//! shape="Settings", member="VocabularyName")`, `smithy_query(query="doc",
//! shape="CreateVocabularyRequest", member="Phrases")` and the same shape's
//! `LanguageCode`). A term the base word set does not hold therefore reaches a transcript
//! only through such a vocabulary — one the Region holds, whose build is READY and whose
//! language is the job's — and a job that applies none transcribes the words of its
//! language alone. That is what makes naming a vocabulary OBSERVABLE: the same media
//! transcribes differently with and without one.
//!
//! WHERE THE BASE WORD SET COMES FROM: a bundled word list of the language, the maintained
//! `random_word` lists, read here and never written. A list is a language's words, not a
//! service's data, so nothing about a job, a Region or a request reaches it. This emulator
//! bundles the list of ONE language ([`base_word_list`]); a job transcribing a language it
//! holds no list for has no word set to be outside of, so its recognition constrains
//! nothing rather than refusing words on a word set nobody has.
//!
//! WHAT IS JUDGED AND WHAT IS NOT: each WORD of the speech, on its own. A figure is
//! written as its digits rather than looked up, a compound is its parts, and a contraction
//! or possessive is the word it is formed from ([`Recogniser::produces`]). Nothing here
//! invents a word for one it did not recognise: an unrecognised word is simply not
//! produced, which is the audio having carried a term the recogniser could not have known.

use super::*;

/// The word list this emulator bundles for the language `language_code` is spoken in, or
/// `None` for a language it bundles none for.
///
/// The ENTRIES are that language's words in lower case, SORTED, which is what makes a
/// lookup a binary search over a list nobody copies ([`Recogniser::holds`]).
fn base_word_list(language_code: &str) -> Option<&'static [&'static str]> {
    let code = language_code.trim().to_ascii_lowercase();
    match primary_subtag(&code) {
        // Every English locale (`en-US`, `en-GB`, `en-AU`, ... of the modelled
        // `LanguageCode` catalog) is the same language and shares its words.
        "en" => Some(::random_word::all(::random_word::Lang::En)),
        _ => None,
    }
}

/// The recogniser ONE job transcribes its media with: the base word set of the language it
/// transcribes, extended by the terms of the custom vocabulary it applies.
pub struct Recogniser {
    /// The language's own words ([`base_word_list`]), or `None` where this emulator holds
    /// no list for it — a recogniser that constrains nothing.
    base: Option<&'static [&'static str]>,
    /// The language being transcribed, which decides how the words it produced are WRITTEN
    /// ([`super::written_speech`]); `None` for a job whose language is not known.
    language: Option<String>,
    /// The terms the applied custom vocabulary adds, in lower case: each phrase whole and
    /// each word of a multi-word phrase, since a phrase is recognised as the words it is
    /// spoken as.
    terms: BTreeSet<String>,
}

impl ::std::fmt::Debug for Recogniser {
    /// How BIG the word set is rather than what is in it: a language's list runs to
    /// hundreds of thousands of words, and no diagnostic is served by printing them.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("Recogniser")
            .field("base_words", &self.base.map(<[&str]>::len))
            .field("terms", &self.terms.len())
            .finish()
    }
}

impl Recogniser {
    /// The recogniser for a job transcribing `language` with `terms` added to its word
    /// set.
    pub fn new(language: Option<&str>, terms: &[String]) -> Self {
        let mut added = BTreeSet::new();
        for term in terms {
            let term = term.trim().to_lowercase();
            if term.is_empty() {
                continue;
            }
            // "If you want to add a multi-word phrase, separate the words with a hyphen"
            // is how a vocabulary spells one, and the audio carries those words
            // separately, so each word of a phrase is a term of the word set too.
            added.extend(
                term.split([' ', '\t', '-'])
                    .filter(|word| !word.is_empty())
                    .map(str::to_string),
            );
            added.insert(term);
        }
        Self {
            base: language.and_then(base_word_list),
            language: language.map(str::to_string),
            terms: added,
        }
    }

    /// Whether this recogniser could produce `token`.
    ///
    /// A recogniser with no word list for its language constrains nothing, so everything
    /// the media carried is produced. Otherwise:
    ///
    /// * a token carrying no letter is a FIGURE, written as its digits rather than looked
    ///   up in a word set — "500" is not an entry of any language's word list;
    /// * a hyphenated compound is produced where each of its parts is, since the recogniser
    ///   knows the parts and the writing joins them;
    /// * everything else is produced where the word set holds the word, or the word a
    ///   contraction or possessive is formed from ([`lexical_forms`]).
    pub fn produces(&self, token: &str) -> bool {
        let Some(base) = self.base else {
            return true;
        };
        if !token.chars().any(char::is_alphabetic) {
            return true;
        }
        token
            .split(['-', '\u{2011}'])
            .filter(|part| part.chars().any(char::is_alphanumeric))
            .all(|part| self.holds(base, part))
    }

    /// Whether the word set holds `part` — the applied terms first, then the language's
    /// own list.
    fn holds(&self, base: &[&str], part: &str) -> bool {
        lexical_forms(part).iter().any(|form| {
            self.terms.contains(form)
                || base.binary_search(&form.as_str()).is_ok()
                // The list is a SORTED SPAN of the language's words, and it begins at its
                // first entry: a word sorting before that entry lies outside the span the
                // list covers, so the list saying nothing about it is not the language
                // lacking it. Judged by the data in hand rather than read as a verdict it
                // cannot give.
                || base.first().is_some_and(|first| form.as_str() < *first)
        })
    }

    /// The speech `speech` once this recogniser has heard it: every utterance in audio
    /// order, holding the words it produced as the transcript WRITES them, and no utterance
    /// it produced no word of.
    ///
    /// An utterance of words the recogniser could not produce is DROPPED rather than kept
    /// empty, exactly as a stretch of audio carrying no speech is: a segment of a
    /// transcript document stands for an utterance that was transcribed.
    ///
    /// What it produced is then written the way a transcript of this language writes it —
    /// a spoken number in digits ([`super::written_speech::as_written`]) — because a
    /// transcript is written text and every transcription path of this service writes one.
    pub fn heard(&self, speech: &[SpokenUtterance]) -> Vec<SpokenUtterance> {
        let produced: Vec<SpokenUtterance> = speech
            .iter()
            .filter_map(|utterance| {
                let words: Vec<SpokenWord> = utterance
                    .words
                    .iter()
                    .filter(|word| self.produces(&word.text))
                    .cloned()
                    .collect();
                (!words.is_empty()).then(|| SpokenUtterance {
                    words,
                    ..utterance.clone()
                })
            })
            .collect();
        as_written(self.language.as_deref(), produced)
    }
}

/// The forms of `word` a word-set lookup tries, lower case and free of the punctuation
/// around a word: the word itself, and the word a CONTRACTION or a POSSESSIVE is formed
/// from — "doesn't" is "does" said with a clitic, "the team's" is "team" with one, and a
/// base model that knows the word knows the forms it is spoken in.
fn lexical_forms(word: &str) -> Vec<String> {
    let lowered: String = word
        .to_lowercase()
        .replace('\u{2019}', "'")
        .trim_matches(|ch: char| !ch.is_alphanumeric() && ch != '\'')
        .to_string();
    let mut forms = vec![lowered.clone()];
    if let Some(stem) = lowered.strip_suffix("n't") {
        forms.push(stem.to_string());
    }
    if let Some((stem, _)) = lowered.rsplit_once('\'') {
        forms.push(stem.to_string());
    }
    forms.retain(|form| !form.is_empty());
    forms
}

impl ComAmazonawsTranscribeTranscribeState {
    /// The terms the custom vocabulary `name` adds to the word set of a job transcribing
    /// `language` in `region` — EMPTY where the job names none, where this Region holds no
    /// vocabulary of that name, or where the one it holds is not a vocabulary that job may
    /// apply.
    ///
    /// Two conditions decide that, both the model's own: the build has to have SUCCEEDED
    /// ("If the state is READY, you can use the custom vocabulary"), and the terms have to
    /// be in the language the job transcribes, since "a custom vocabulary can only be used
    /// to transcribe files in the same language as the custom vocabulary"
    /// (`smithy_query(query="doc", shape="CreateVocabularyRequest",
    /// member="LanguageCode")`). A start already refuses a name this Region does not hold
    /// or holds unbuilt ([`Self::unheld_reference_error`]); what is decided HERE is what a
    /// stored job's recognition does with the vocabulary it kept.
    ///
    /// Takes `&mut self` and `now` because the state compared against is the one the CLOCK
    /// already owes the vocabulary, materialised first exactly as every reader of that
    /// family materialises it.
    pub fn applied_vocabulary_terms(
        &mut self,
        region: &str,
        now: SystemTime,
        language: Option<&str>,
        name: Option<&str>,
    ) -> Vec<String> {
        let (Some(name), Some(language)) = (name, language) else {
            return Vec::new();
        };
        let Some(record) = self.vocabulary_mut(region, name, now) else {
            return Vec::new();
        };
        if record.state != VOCABULARY_STATE_READY
            || !is_same_language(&record.language_code, language)
        {
            return Vec::new();
        }
        record.phrases.clone()
    }

    /// The terms the custom MEDICAL vocabulary `name` adds, on the two conditions
    /// [`Self::applied_vocabulary_terms`] states for the family beside it — the same
    /// `VocabularyState` and the same one-language rule, over the table file's own terms.
    pub fn applied_medical_vocabulary_terms(
        &mut self,
        region: &str,
        now: SystemTime,
        language: Option<&str>,
        name: Option<&str>,
    ) -> Vec<String> {
        let (Some(name), Some(language)) = (name, language) else {
            return Vec::new();
        };
        let Some(record) = self.medical_vocabulary_mut(region, name, now) else {
            return Vec::new();
        };
        if record.state != VOCABULARY_STATE_READY
            || !is_same_language(&record.language_code, language)
        {
            return Vec::new();
        }
        record.terms.clone()
    }
}

/// Whether a custom vocabulary recorded for `vocabulary` is in the language a job
/// transcribing `job` may apply it to: the same language code, compared the way the model
/// spells its catalog (`en-US`), case aside.
fn is_same_language(vocabulary: &str, job: &str) -> bool {
    vocabulary.trim().eq_ignore_ascii_case(job.trim())
}

/// The recogniser a job of `language` applying the custom vocabulary `vocabulary`
/// transcribes with — the one place a job start turns the resources it names into the word
/// set its media is recognised against.
pub fn job_recogniser(
    store: &mut ComAmazonawsTranscribeTranscribeState,
    region: &str,
    now: SystemTime,
    language: Option<&str>,
    vocabulary: Option<&str>,
) -> Recogniser {
    let terms = store.applied_vocabulary_terms(region, now, language, vocabulary);
    Recogniser::new(language, &terms)
}

/// The recogniser a MEDICAL job of `language` applying the custom medical vocabulary
/// `vocabulary` transcribes with ([`job_recogniser`] over the medical family).
pub fn medical_job_recogniser(
    store: &mut ComAmazonawsTranscribeTranscribeState,
    region: &str,
    now: SystemTime,
    language: Option<&str>,
    vocabulary: Option<&str>,
) -> Recogniser {
    let terms = store.applied_medical_vocabulary_terms(region, now, language, vocabulary);
    Recogniser::new(language, &terms)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One utterance of `words`, timed a word every 400 ms, as the speech of a recording
    /// reaches a recogniser.
    fn utterance(words: &[&str]) -> SpokenUtterance {
        SpokenUtterance {
            start_ms: 0,
            language: None,
            voice: None,
            words: words
                .iter()
                .enumerate()
                .map(|(index, text)| SpokenWord {
                    text: (*text).to_string(),
                    start_ms: index as u64 * 400,
                    end_ms: index as u64 * 400 + 350,
                })
                .collect(),
        }
    }

    /// The text a recogniser hearing `words` of `language` with `terms` added produces.
    fn heard(language: Option<&str>, terms: &[&str], words: &[&str]) -> String {
        let terms: Vec<String> = terms.iter().map(|term| (*term).to_string()).collect();
        let recogniser = Recogniser::new(language, &terms);
        transcript_text(&recogniser.heard(&[utterance(words)]))
    }

    /// RULE: a term the language's base word set does not hold is produced only by a job
    /// whose applied custom vocabulary lists it; the words of the language around it are
    /// produced either way.
    ///
    /// The rows differ along what the rule generalises over: which invented term the audio
    /// carries (one made-up word, another of a different shape, a made-up compound), how
    /// often it is spoken, and whether the vocabulary applied to the job lists that term,
    /// a different one, or nothing at all.
    #[test]
    fn an_invented_term_is_produced_only_where_a_vocabulary_lists_it() {
        /// case, the applied terms, the spoken words, the expected transcript.
        type Row<'a> = (&'a str, &'a [&'a str], &'a [&'a str], &'a str);
        let spoken: &[&str] = &[
            "Our", "newest", "product", "is", "called", "Zorvexa", "and", "the", "team",
            "loves", "Zorvexa",
        ];
        let rows: &[Row<'_>] = &[
            (
                "no vocabulary at all",
                &[],
                spoken,
                "Our newest product is called and the team loves",
            ),
            (
                "a vocabulary listing the invented term",
                &["Zorvexa"],
                spoken,
                "Our newest product is called Zorvexa and the team loves Zorvexa",
            ),
            (
                "a vocabulary listing other terms",
                &["Quindalor", "Vexalite"],
                spoken,
                "Our newest product is called and the team loves",
            ),
            (
                "another invented term, with no vocabulary",
                &[],
                &["the", "patient", "takes", "Trevomycin", "daily"],
                "the patient takes daily",
            ),
            (
                "the same term, listed",
                &["Trevomycin"],
                &["the", "patient", "takes", "Trevomycin", "daily"],
                "the patient takes Trevomycin daily",
            ),
            (
                "a multi-word phrase, listed as a vocabulary spells one",
                &["Zorvexa-Plus"],
                &["we", "ship", "Zorvexa", "Plus", "today"],
                "we ship Zorvexa Plus today",
            ),
        ];
        for (case, terms, words, expected) in rows {
            let actual = heard(Some("en-US"), terms, words);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the words of the language itself are produced — whatever form they are spoken
    /// in — so recognising a recording is not a filter on how a word is written.
    ///
    /// The rows span the forms a word reaches a recogniser in: an inflection, a figure, a
    /// hyphenated compound, a contraction, a possessive, and a word in the stretch of the
    /// alphabet the bundled list does not reach (see [`Recogniser::holds`]).
    #[test]
    fn the_words_of_the_language_are_produced_in_every_form_they_are_spoken_in() {
        let rows: &[(&str, &[&str])] = &[
            ("plain words", &["patient", "takes", "metformin"]),
            ("inflections", &["walked", "walking", "walks"]),
            ("figures and their units", &["500", "milligrams", "2"]),
            ("a hyphenated compound", &["well-known", "double-check"]),
            ("contractions", &["doesn't", "they're", "we'll", "don't"]),
            ("a possessive", &["the", "team's", "report"]),
            ("mixed case", &["Patient", "TAKES", "Metformin"]),
            ("words before the list's first entry", &["a", "about", "above"]),
        ];
        for (case, words) in rows {
            let actual = heard(Some("en-US"), &[], words);
            assert_eq!(
                actual,
                words.join(" "),
                "case {case:?}: expected every word of the language, got {actual:?}"
            );
        }
    }

    /// RULE: a recogniser with no word list for the language it transcribes constrains
    /// nothing — there is no word set for a word to be outside of — so the speech reaches
    /// the transcript as the audio carried it.
    #[test]
    fn a_language_no_list_is_held_for_constrains_nothing() {
        let words = &["Zorvexa", "ist", "unser", "neuestes", "Produkt"];
        for (case, language) in [
            ("a language this emulator holds no list for", Some("de-DE")),
            ("a job whose language is not known yet", None),
        ] {
            let actual = heard(language, &[], words);
            assert_eq!(
                actual,
                words.join(" "),
                "case {case:?}: expected the speech as the audio carried it, got {actual:?}"
            );
        }
    }

    /// RULE: an utterance the recogniser produced no word of is not transcribed at all,
    /// and the utterances around it keep their order and their times.
    #[test]
    fn an_utterance_of_unrecognised_words_is_not_transcribed() {
        let recogniser = Recogniser::new(Some("en-US"), &[]);
        let speech = vec![
            utterance(&["the", "patient", "arrived"]),
            SpokenUtterance {
                start_ms: 3_000,
                language: None,
                voice: None,
                words: vec![SpokenWord {
                    text: "Zorvexa".to_string(),
                    start_ms: 3_000,
                    end_ms: 3_400,
                }],
            },
            SpokenUtterance {
                start_ms: 6_000,
                language: None,
                voice: None,
                words: vec![SpokenWord {
                    text: "today".to_string(),
                    start_ms: 6_000,
                    end_ms: 6_400,
                }],
            },
        ];
        let heard = recogniser.heard(&speech);
        let texts: Vec<String> = heard
            .iter()
            .map(|utterance| transcript_text(::std::slice::from_ref(utterance)))
            .collect();
        assert_eq!(
            texts,
            vec!["the patient arrived".to_string(), "today".to_string()],
            "expected the utterances that were transcribed, got {texts:?}"
        );
        assert_eq!(
            heard[1].start_ms, 6_000,
            "expected the surviving utterance's own time, got {:?}",
            heard[1]
        );
    }
}
