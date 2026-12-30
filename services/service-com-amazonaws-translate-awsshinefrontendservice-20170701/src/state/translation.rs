// SPDX-License-Identifier: CC0-1.0

//! The translation stage every translate surface of this service answers from:
//! the one place the text a served translation carries is decided.
//!
//! A text is translated word by word. The scan below walks it once from left to
//! right and, at each word, writes the target language's word for it: the terms
//! of the custom terminology the request named first, because those are the
//! caller's own renderings and the service documents them as the renderings to
//! apply, and otherwise the bilingual lexicon of the pair ([`super::bilingual`]).
//! Everything that is not a word — the spacing, the punctuation, the digits, the
//! markup a document carries its text in — is written back exactly where it
//! stood.
//!
//! Nothing is synthesised to look translated: every word the answer carries is
//! a word the terminology or one of the lexicons states. The lexicons are indexed
//! by headword, and a word of the text written in another form of a headword — an
//! inflection, or one of the words English DERIVES from a headword
//! ([`super::derivation`]) — reaches that headword's entry, so the answer is in
//! the target language throughout rather than part target language and part
//! source. What no entry accounts for in any form is a name, a code or a figure,
//! which the service does not translate either and which therefore stands exactly
//! where it was written.
//!
//! `TranslateText`, `TranslateDocument` and the batch data plane all answer from
//! [`Transform::render`], so one text is answered the same way whether it
//! arrives as text, inside a document, or as a document of a batch job.

use std::cell::Cell;
use std::collections::BTreeMap;

use super::bilingual::Dictionary;
use super::MAX_APPLIED_TERMS;
use crate::ops::types::TranslationSettings;
/// How many bytes one scan may COMPARE against the stored terms, per REQUEST.
///
/// At each word start the scan attempts the stored terms that can begin there,
/// and one attempt costs at most that term's own length — so the work is the
/// product of the text's length, how many terms begin with the byte at a
/// position, and how long those terms are. Bounding each factor on its own
/// leaves that product free: a terminology whose terms all share a long prefix
/// with the request's text would make one request compare for far longer than
/// the answer it produces. This bounds the product. The allowance is held by the
/// [`Transform`], which one request builds once, so a document made of many text
/// nodes compares no more than the same text in a single node — the scan of a
/// segment that meets the bound stops where it stops and reports it, and the
/// calling operation refuses. The bound is this emulator's own, and it is far
/// above what a terminology of the documented size costs over text of the
/// documented size.
pub const MAX_MATCH_COMPARISON_BYTES: usize = 64 * 1024 * 1024;

/// The terms of one request's custom terminology, indexed by the byte a match
/// can begin at, with the comparison allowance that request has left.
///
/// Built once per request and applied to every text segment of it, so the work
/// one request can ask for is bounded whatever it splits its text across.
pub struct Transform<'t> {
    by_first_byte: BTreeMap<u8, Vec<(&'t str, &'t str)>>,
    /// What is left of [`MAX_MATCH_COMPARISON_BYTES`] for this request.
    comparable: Cell<usize>,
}

impl<'t> Transform<'t> {
    /// The transform for one request: the `(source text, target text)` pairs the
    /// terminology it named provides for its language pair, longest source
    /// first, so a phrase wins over a word inside it.
    pub fn new(terminology: &'t [(String, String)]) -> Self {
        // Which terms can begin at a given byte, each list in the order the
        // caller sorted the terms in (longest source first), so the first
        // candidate that matches here is the same one the whole table would
        // have yielded. A term with no source text indexes under no byte, which
        // is the term that could never match.
        let mut by_first_byte: BTreeMap<u8, Vec<(&'t str, &'t str)>> = BTreeMap::new();
        for (source, target) in terminology {
            if let Some(first) = source.as_bytes().first() {
                by_first_byte
                    .entry(*first)
                    .or_default()
                    .push((source.as_str(), target.as_str()));
            }
        }
        Self {
            by_first_byte,
            comparable: Cell::new(MAX_MATCH_COMPARISON_BYTES),
        }
    }

    /// Whether this request named a terminology that provides any term at all
    /// for its pair.
    pub fn is_empty(&self) -> bool {
        self.by_first_byte.is_empty()
    }

    /// The translation of `text` through `dictionary`, and the terms of the
    /// custom terminology it applied.
    ///
    /// One left-to-right pass. At a word start the stored terms indexed under
    /// the byte the text is at are attempted, longest source first, and a term
    /// that matches as a whole word is written as its target text and reported;
    /// otherwise the word the text is at is written as the lexicon's word for
    /// it, or as itself where no lexicon of the pair holds it. A term can only
    /// match where its first byte does, so a position attempts the terms indexed
    /// under that byte rather than the whole table, and the bytes those attempts
    /// compare are charged against [`MAX_MATCH_COMPARISON_BYTES`] for the whole
    /// request.
    ///
    /// At most [`MAX_APPLIED_TERMS`] terms are reported: "A maximum of 250 terms
    /// will be returned, and the specific terms applied will be the first 250
    /// terms in the source text".
    ///
    /// `mask_profanity` is the `Profanity` setting: "you want to mask profane
    /// words and phrases in your translation output", for which "Amazon
    /// Translate replaces them with the grawlix string `?$#@$`"
    /// ([`PROFANITY_GRAWLIX`]), so each word of the OUTPUT the profanity
    /// analyser reads as profane is written as that string instead.
    ///
    /// `budget` is how many characters the answer may still carry: a translation
    /// that would pass it stops and is reported through [`Rendered::overflowed`],
    /// which the calling operation refuses, so no answer is ever quietly
    /// shortened.
    pub fn render(
        &self,
        text: &str,
        dictionary: &Dictionary,
        mask_profanity: bool,
        budget: usize,
    ) -> Rendered<'t> {
        let mut rendered = Rendered {
            text: String::new(),
            applied: Vec::new(),
            exhausted: false,
            overflowed: false,
        };
        // The characters already written, carried rather than recounted: a long
        // text is written a word at a time, and re-counting the whole of it per
        // word would cost the square of its length.
        let mut written = 0usize;
        let mut remaining = text;
        let mut previous: Option<char> = None;

        while !remaining.is_empty() {
            let at_word_start = previous.is_none_or(|character| !is_word_character(character));
            let candidates = remaining
                .as_bytes()
                .first()
                .filter(|_| at_word_start)
                .and_then(|first| self.by_first_byte.get(first));
            let mut matched = None;
            for (source, target) in candidates.into_iter().flatten().copied() {
                // One attempt costs at most the term's own length, and it is
                // charged BEFORE the attempt is made, so the comparison work of
                // one request is bounded whatever the stored terms look like.
                let cost = source.len().min(remaining.len());
                if self.comparable.get() < cost {
                    rendered.exhausted = true;
                    return rendered;
                }
                self.comparable.set(self.comparable.get() - cost);
                let Some(tail) = remaining.strip_prefix(source) else {
                    continue;
                };
                let ends_word = tail
                    .chars()
                    .next()
                    .is_none_or(|character| !is_word_character(character));
                if ends_word {
                    matched = Some((source, target));
                    break;
                }
            }

            // What this position writes, and how far the scan moves past it: a
            // stored term, the lexicon's word for the word the text is at, or
            // the text's own character. A position the scan can read nothing at
            // all at ends it, so no step of it can be empty.
            let step = match matched {
                Some((source, target)) => {
                    Some((target.to_string(), source.len(), Some((source, target))))
                }
                None => match leading_word(remaining).filter(|_| at_word_start) {
                    Some(word) => Some((
                        written_word(word, dictionary, mask_profanity),
                        word.len(),
                        None,
                    )),
                    None => remaining
                        .chars()
                        .next()
                        .map(|character| (character.to_string(), character.len_utf8(), None)),
                },
            };
            let Some((write, advance, applied)) = step else {
                break;
            };

            let characters = write.chars().count();
            if written + characters > budget {
                rendered.overflowed = true;
                return rendered;
            }
            rendered.text.push_str(&write);
            written += characters;
            if let Some((source, target)) = applied {
                if !rendered.applied.iter().any(|(seen, _)| *seen == source)
                    && rendered.applied.len() < MAX_APPLIED_TERMS
                {
                    rendered.applied.push((source, target));
                }
            }
            previous = remaining
                .get(..advance)
                .and_then(|written| written.chars().next_back());
            remaining = remaining.get(advance..).unwrap_or_default();
        }

        rendered
    }
}

/// `Formality`'s two values (`smithy_query shape=Formality`).
pub const FORMALITY_FORMAL: &str = "FORMAL";
/// The other one (same shape).
pub const FORMALITY_INFORMAL: &str = "INFORMAL";

/// `Profanity`'s one value (`smithy_query shape=Profanity`).
pub const PROFANITY_MASK: &str = "MASK";

/// `Brevity`'s one value (`smithy_query shape=Brevity`).
pub const BREVITY_ON: &str = "ON";

/// The formality a request asked for.
pub fn formality(settings: Option<&TranslationSettings>) -> Option<&str> {
    settings.and_then(|settings| settings.formality.as_deref())
}

/// The profanity setting a request asked for.
pub fn profanity(settings: Option<&TranslationSettings>) -> Option<&str> {
    settings.and_then(|settings| settings.profanity.as_deref())
}

/// The settings the translation of a text into `target_language_code` really
/// applied, which is what `AppliedSettings` reports ("Optional settings that
/// modify the translation output").
///
/// * `Formality` is applied where the target language draws the register
///   distinction a formality is written in ([`super::bilingual::formal_register`]);
///   a language that draws none "will ignore the formality setting"
///   (`smithy_query shape=TranslationSettings member=Formality`), so it is not
///   reported for one.
/// * `Profanity` is applied as asked: the words of the output the analyser
///   reads as profane are written as [`PROFANITY_GRAWLIX`].
/// * `Brevity` "reduces the length of the translation output" by saying the
///   same thing in fewer words. A translation here writes one word per word of
///   the text and holds no shorter rendering of any of them, so the setting
///   modifies nothing and is not reported as having been applied — the
///   translation proceeds with it turned off, which is what the member
///   documents for a request whose brevity cannot be served.
///
/// `None` when the request asked for nothing the translation applied, which is
/// how an optional member with nothing to say is left out.
pub fn applied_settings(
    settings: Option<&TranslationSettings>,
    target_language_code: &str,
) -> Option<TranslationSettings> {
    let applied = TranslationSettings {
        formality: formality(settings)
            .filter(|_| !super::bilingual::formal_register(target_language_code).is_empty())
            .map(ToString::to_string),
        profanity: profanity(settings).map(ToString::to_string),
        brevity: None,
    };
    (applied.formality.is_some() || applied.profanity.is_some()).then_some(applied)
}

/// The string a masked word is written as: "To mask profane words and phrases,
/// 5-character sequence is used for each profane word or phrase, regardless of
/// the length or number of words" (`smithy_query shape=TranslationSettings
/// member=Profanity`).
pub const PROFANITY_GRAWLIX: &str = "?$#@$";

/// What the translation writes for one word of the text: the target language's
/// word for it, or the word as it was written where no lexicon of the pair
/// holds it — and the grawlix in place of either where the request asked for
/// profanity masking and the analyser reads the written word as profane.
///
/// The analysis is the `rustrict` crate's, over the word the answer would carry,
/// so what is masked is the profanity of the OUTPUT, which is what the setting
/// is about.
fn written_word(word: &str, dictionary: &Dictionary, mask_profanity: bool) -> String {
    let written = dictionary
        .word(word)
        .unwrap_or_else(|| word.to_string());
    if mask_profanity && is_profane(&written) {
        return PROFANITY_GRAWLIX.to_string();
    }
    written
}

/// Whether the profanity analyser reads one word as profane.
fn is_profane(word: &str) -> bool {
    ::rustrict::Censor::from_str(word)
        .analyze()
        .is(::rustrict::Type::PROFANE)
}

/// Whether `character` is part of a WORD rather than a boundary between two.
///
/// A letter or a digit is, and so is a COMBINING MARK: a mark is written on the
/// character before it and belongs to the word that character spells, which is
/// what makes a Devanagari conjunct or a dotted consonant ONE word rather than
/// the pieces its virama or nukta separates. The model's own `Text` pattern
/// spells a text as marks and non-marks together (`smithy_query
/// shape=BoundedLengthString`), so a word of one is a word here too. The
/// category is read from the Unicode database (`unicode-properties`) rather
/// than listed here.
fn is_word_character(character: char) -> bool {
    use ::unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};

    character.is_alphanumeric() || character.general_category_group() == GeneralCategoryGroup::Mark
}

/// The word `text` begins with: the run of letters and digits at its front, or
/// `None` when it begins with something that is not part of a word.
///
/// A word is the unit the lexicon is indexed by, so the scan reads one whole
/// word at a time rather than a character: the text's spacing and punctuation
/// are what separate them, and are written back where they stood.
fn leading_word(text: &str) -> Option<&str> {
    let end = text
        .char_indices()
        .find(|(_, character)| !is_word_character(*character))
        .map_or(text.len(), |(index, _)| index);
    (end > 0).then(|| &text[..end])
}

/// One answered translation: the text served, the terms of the custom
/// terminology that were applied to it, and the two ways a scan can stop short.
#[derive(Debug, Clone)]
pub struct Rendered<'t> {
    /// The translated text.
    pub text: String,
    /// The `(source text, target text)` pairs of the custom terminology that
    /// were applied, in the order they first occur in the text.
    pub applied: Vec<(&'t str, &'t str)>,
    /// `true` when the request's comparison allowance ran out before the scan
    /// reached the end of the text.
    pub exhausted: bool,
    /// `true` when the translation would have passed `budget`: the calling
    /// operation answers its own modelled size refusal rather than a
    /// translation that says less than it should.
    pub overflowed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The terms of a custom terminology, as the store holds them.
    fn terms(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(source, target)| ((*source).to_string(), (*target).to_string()))
            .collect()
    }

    /// The dictionary of one pair, in the plain register.
    fn dictionary(source: &str, target: &str) -> Dictionary {
        Dictionary::for_pair(source, target, false)
    }

    /// RULE: the translation of a text is its words written in the target
    /// language, with everything that is not a word left where it stood.
    ///
    /// The rows vary what the rule generalises over: the pair, the case the
    /// words are written in, the punctuation between them, and a word the
    /// lexicon has no entry for. A word is written in the ONE form the lexicon
    /// holds for the headword it stands for, which is why the article of the
    /// last row comes back in that form rather than agreeing with its noun.
    #[test]
    fn a_text_is_answered_as_its_words_in_the_target_language() {
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "English into Spanish",
                "en",
                "es",
                "the harbor lights glow at night",
                "el puerto luces resplandecer en noche",
            ),
            (
                "the same text into French",
                "en",
                "fr",
                "the harbor lights glow at night",
                "le port lumières luire à nuit",
            ),
            (
                "a capitalised sentence with its punctuation",
                "en",
                "es",
                "The parcel arrives on the sixth of august.",
                "El paquete llega en el sexto de agosto.",
            ),
            (
                "a word no lexicon holds, carried through as written",
                "en",
                "es",
                "the Kowalski parcel",
                "el Kowalski paquete",
            ),
            (
                "Spanish back into English",
                "es",
                "en",
                "el paquete llega en agosto",
                "the parcel arrives in august",
            ),
            (
                "a pair with English on neither side",
                "es",
                "fr",
                "la casa",
                "le maison",
            ),
            (
                "a plural with no row of its own, written in the form the lexicon holds",
                "en",
                "es",
                "the parcels",
                "el paquete",
            ),
            (
                "digits and spacing left where they stood",
                "en",
                "es",
                "page 3 of 4",
                "página 3 de 4",
            ),
        ];

        for (case, source, target, text, expected) in rows {
            let transform = Transform::new(&[]);
            let rendered = transform.render(text, &dictionary(source, target), false, 20_000);
            assert_eq!(
                rendered.text, *expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                rendered.text
            );
            assert!(
                !rendered.overflowed && !rendered.exhausted,
                "case {case:?}: the scan ran to the end, got {rendered:?}"
            );
        }
    }

    /// RULE: a COMBINING MARK is part of the word it is written in, so a text
    /// whose words carry one is translated word by word like any other — the
    /// mark never splits a word into the pieces it stands between.
    ///
    /// The rows span the marks the lexicons' own languages write: the
    /// Devanagari virama a Hindi conjunct is spelled with, the nukta a dotted
    /// consonant carries, and a Latin accent written apart from its letter,
    /// which no lexicon holds and which is therefore carried through whole.
    #[test]
    fn a_word_written_with_a_combining_mark_is_one_word() {
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "a conjunct, written with the virama",
                "en",
                "hi",
                "the children read",
                "वह बच्चे पढ़ना",
            ),
            (
                "the same conjunct read back into English",
                "hi",
                "en",
                "बच्चे",
                "children",
            ),
            (
                "a consonant written with the nukta, read back",
                "hi",
                "en",
                "मेज़",
                "table",
            ),
            (
                "a word written with a combining accent, which no lexicon holds",
                "en",
                "es",
                "the cafe\u{301}",
                "el cafe\u{301}",
            ),
        ];
        for (case, source, target, text, expected) in rows {
            let transform = Transform::new(&[]);
            let rendered = transform.render(text, &dictionary(source, target), false, 20_000);
            assert_eq!(
                rendered.text, *expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                rendered.text
            );
        }
    }

    /// RULE: every word of a text that the lexicons account for — the headwords
    /// they list and the words English derives from those headwords — is written
    /// in the target language, so the text served carries no word of the source
    /// language the service can render.
    ///
    /// The rows span what the rule generalises over: the pair, the kind of affix
    /// the text's words are derived with, and where in the text the derived word
    /// stands. Each row states the whole answer, and each is also checked to
    /// carry none of its own source words.
    #[test]
    fn a_text_whose_words_are_derived_is_answered_in_the_target_language() {
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "a material adjective, into German",
                "en",
                "de",
                "the old wooden bridge",
                "der alt Holz Brücke",
            ),
            (
                "the same phrase into Spanish",
                "en",
                "es",
                "the old wooden bridge",
                "el viejo madera puente",
            ),
            (
                "the same phrase into French",
                "en",
                "fr",
                "the old wooden bridge",
                "le vieux bois pont",
            ),
            (
                "an adverb and a superlative",
                "en",
                "de",
                "the oldest bridge stands quietly",
                "der alt Brücke steht ruhig",
            ),
            (
                "a privative suffix mid-sentence",
                "en",
                "de",
                "a waterless river",
                "ein ohne Wasser Fluss",
            ),
            (
                "a negating prefix at the front",
                "en",
                "es",
                "unhappy friends drink",
                "no feliz amigo beber",
            ),
        ];

        for (case, source, target, text, expected) in rows {
            let transform = Transform::new(&[]);
            let rendered = transform.render(text, &dictionary(source, target), false, 20_000);
            assert_eq!(
                rendered.text, *expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                rendered.text
            );
            let answered: Vec<String> = rendered
                .text
                .to_lowercase()
                .split_whitespace()
                .map(ToString::to_string)
                .collect();
            for word in text.split_whitespace() {
                assert!(
                    !answered.iter().any(|written| *written == word.to_lowercase()),
                    "case {case:?}: the source word {word:?} is still in {:?}",
                    rendered.text
                );
            }
        }
    }

    /// RULE: a term of the custom terminology the request named is the rendering
    /// of the text it matches, and is reported as applied — a phrase before the
    /// word inside it, and only at a whole-word boundary.
    #[test]
    fn a_stored_term_renders_the_text_it_matches() {
        let stored = terms(&[("new book", "le nouveau livre"), ("book", "livre")]);
        let transform = Transform::new(&stored);
        let rendered = transform.render(
            "the new book and the book",
            &dictionary("en", "fr"),
            false,
            20_000,
        );
        assert_eq!(
            rendered.text, "le le nouveau livre et le livre",
            "the phrase wins over the word inside it, got {:?}",
            rendered.text
        );
        assert_eq!(
            rendered.applied,
            vec![("new book", "le nouveau livre"), ("book", "livre")],
            "both terms are reported, in the order they occur"
        );

        // A term matches only as a whole word, so a longer word that merely
        // begins with it is translated by the lexicon instead.
        let stored = terms(&[("hello", "bonjour")]);
        let transform = Transform::new(&stored);
        let rendered = transform.render("othello hello", &dictionary("en", "fr"), false, 20_000);
        assert_eq!(
            rendered.text, "othello bonjour",
            "got {:?}",
            rendered.text
        );
    }

    /// RULE: a translation that would pass what the answer can carry stops and
    /// says so, so the calling operation refuses rather than answering a text
    /// that states less than it should.
    #[test]
    fn a_translation_past_the_budget_reports_it() {
        let transform = Transform::new(&[]);
        let rendered = transform.render("the harbor", &dictionary("en", "es"), false, 3);
        assert!(
            rendered.overflowed,
            "a budget of three characters is passed, got {rendered:?}"
        );
        let rendered = transform.render("the", &dictionary("en", "es"), false, 2);
        assert_eq!(
            rendered.text, "el",
            "what fits is written, got {:?}",
            rendered.text
        );
    }

    /// RULE: with the profanity setting on, every word of the OUTPUT the
    /// analyser reads as profane is written as the grawlix, whatever its length
    /// or language, and every other word is written as the translation writes
    /// it; with the setting off the output carries the words themselves.
    #[test]
    fn profanity_masking_writes_the_grawlix_for_each_profane_word() {
        let transform = Transform::new(&[]);
        let profane: Vec<&str> = ["shit", "fuck", "asshole"]
            .into_iter()
            .filter(|word| is_profane(word))
            .collect();
        assert!(
            !profane.is_empty(),
            "the profanity analyser must read at least one of the words as profane"
        );
        for word in profane {
            let text = format!("the {word} parcel");
            let masked = transform.render(&text, &dictionary("en", "es"), true, 20_000);
            assert_eq!(
                masked.text,
                format!("el {PROFANITY_GRAWLIX} paquete"),
                "case {word:?}: expected the grawlix in place of the word, got {:?}",
                masked.text
            );
            let plain = transform.render(&text, &dictionary("en", "es"), false, 20_000);
            assert!(
                plain.text.contains(word) && !plain.text.contains(PROFANITY_GRAWLIX),
                "case {word:?}: with masking off the word is written, got {:?}",
                plain.text
            );
        }

        // A text with nothing profane in it is written the same way either way:
        // the setting masks profanity, and changes nothing else.
        let text = "the parcel arrives at the harbor";
        assert_eq!(
            transform
                .render(text, &dictionary("en", "es"), true, 20_000)
                .text,
            transform
                .render(text, &dictionary("en", "es"), false, 20_000)
                .text,
            "masking changes only the words the analyser reads as profane"
        );
    }
}
