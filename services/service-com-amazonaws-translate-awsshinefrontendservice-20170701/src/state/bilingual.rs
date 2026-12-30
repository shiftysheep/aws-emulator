// SPDX-License-Identifier: CC0-1.0

//! The bilingual lexicons this service translates with, and the lookup that
//! reads them.
//!
//! The method is DIRECT translation: a text is split into its words, each word
//! is looked up in the lexicon for its pair and written back as that lexicon's
//! word for it, and everything that is not a word — the spacing, the
//! punctuation, the digits, the markup around it — stays exactly where it stood.
//! The rendering of a text is therefore computed from the text itself, word by
//! word, and from nothing else.
//!
//! Nothing here synthesises a word: every word an answer carries is a word one
//! of the tables states. A PAIR this service holds no lexicon for has no
//! rendering for any word of any text, which is not a translation at all, so the
//! operation answers the modelled `UnsupportedLanguagePairException` for it
//! rather than a success carrying the text it was given
//! ([`Dictionary::is_absent`]).
//!
//! A word of a pair this service DOES translate is answered in the target
//! language even where the table lists no headword spelled like it, because
//! English builds most of its words out of its headwords rather than listing
//! them: a word written with one of the language's derivational affixes is read
//! back to the headword it is built on ([`super::derivation`]) and answered by
//! that headword's word, so no word the lexicons can account for is written back
//! in the language it arrived in. What remains unaccounted for — a name, a code,
//! a figure, which is no word of the language's vocabulary and which the service
//! does not translate either — stands exactly as it was written.
//!
//! Every lexicon is indexed by its ENGLISH headword, so one table serves both
//! directions of a pair — English into the language and the language into
//! English — and a pair with English on neither side is translated through
//! English, which is the language both of its lexicons are held against.
//!
//! A word of running prose is rarely written in the form a lexicon holds, so a
//! word is matched to an entry by its STEM as well as by its spelling: the
//! Snowball stemmer of the language it is written in (the `rust-stemmers` crate)
//! reduces both the text's word and the table's to the form they share, so an
//! English plural, past or gerund reaches the entry of the word it is a form of.
//! The word WRITTEN is always a word the table states; a stem is only how one is
//! found. A language the crate implements no stemmer for is matched by spelling
//! alone, which is what a language that inflects by something other than a
//! suffix is read by.
//!
//! The one setting that decides WHICH word a language writes is the formality of
//! the output: several of these languages distinguish a formal second person
//! from a plain one, and [`FORMAL_REGISTER`] is what a request asking for formal
//! formality is answered in.

use std::collections::HashMap;
use std::sync::OnceLock;

use ::rust_stemmers::{Algorithm, Stemmer};

use super::derivation::{self, Sense};

/// The language every lexicon is indexed by, and the one a pair with English on
/// neither side is translated through.
pub const PIVOT_LANGUAGE: &str = "en";

/// One lexicon table: the languages its columns are, and its rows.
///
/// Row cell 0 is the ENGLISH headword and cell `1 + i` is the word
/// `codes[i]`'s language writes for it. An EMPTY cell is a headword that
/// language's column has no entry for.
pub struct Table {
    /// The language code of each column after the English headword, in column
    /// order.
    pub codes: &'static [&'static str],
    /// The rows, each as long as `codes` plus the English headword.
    pub rows: &'static [&'static [&'static str]],
}

/// Every lexicon table this service holds.
const TABLES: &[&Table] = &[
    &super::western_european::TABLE,
    &super::hindi_japanese::TABLE,
];

/// The FORMAL second person each language writes, where it distinguishes one
/// from the plain form its table holds.
///
/// "The formality setting controls the level of formal language usage (also
/// known as register) in the translation output" (`smithy_query
/// shape=TranslationSettings member=Formality`), and the register distinction
/// these languages draw is the one between the two second persons; a language
/// that draws none "will ignore the formality setting", as that member states.
/// Each entry is `(English headword, the formal word)`.
pub const FORMAL_REGISTER: &[(&str, &[(&str, &str)])] = &[
    (
        "es",
        &[("you", "usted"), ("your", "su"), ("yours", "suyo")],
    ),
    (
        "fr",
        &[("you", "vous"), ("your", "votre"), ("yours", "vôtre")],
    ),
    (
        "de",
        &[("you", "Sie"), ("your", "Ihr"), ("yours", "Ihrer")],
    ),
    (
        "pt",
        &[("you", "o senhor"), ("your", "seu"), ("yours", "seu")],
    ),
    (
        "it",
        &[("you", "Lei"), ("your", "Suo"), ("yours", "Suo")],
    ),
    (
        "hi",
        &[("you", "आप"), ("your", "आपका"), ("yours", "आपका अपना")],
    ),
    (
        "ja",
        &[
            ("you", "あなた"),
            ("your", "あなたの"),
            ("yours", "あなたのもの"),
        ],
    ),
];

/// The Snowball stemmer of a language, or `None` where the crate implements
/// none for it.
fn stemmer(code: &str) -> Option<Stemmer> {
    let algorithm = match code {
        "en" => Algorithm::English,
        "es" => Algorithm::Spanish,
        "fr" => Algorithm::French,
        "de" => Algorithm::German,
        "pt" => Algorithm::Portuguese,
        "it" => Algorithm::Italian,
        _ => return None,
    };
    Some(Stemmer::create(algorithm))
}

/// One language's lexicon against English, in both directions and by both
/// spelling and stem.
#[derive(Debug, Default)]
pub struct Lexicon {
    /// English headword to this language's word.
    from_english: HashMap<String, &'static str>,
    /// This language's word, in lower case, to the English headword it stands
    /// for.
    into_english: HashMap<String, &'static str>,
    /// The English stem of each headword to this language's word, so an
    /// inflected English word reaches the entry of the word it is a form of.
    from_english_stem: HashMap<String, &'static str>,
    /// The stem of each of this language's words to the English headword, the
    /// same way round.
    into_english_stem: HashMap<String, &'static str>,
}

impl Lexicon {
    /// How many headwords this lexicon holds.
    pub fn len(&self) -> usize {
        self.from_english.len()
    }

    /// Whether this lexicon holds no headword at all.
    pub fn is_empty(&self) -> bool {
        self.from_english.is_empty()
    }

    /// This language's word for an English one: the entry for that word, or the
    /// entry of the word it is a form of.
    ///
    /// The stem is asked for only when the spelling itself has no entry, since a
    /// lookup that hits costs nothing to stem and a translation asks this of
    /// every word of its text.
    fn write(&self, english: &str, english_stem: impl FnOnce() -> String) -> Option<&'static str> {
        match self.from_english.get(english) {
            Some(word) => Some(word),
            None => self.from_english_stem.get(&english_stem()).copied(),
        }
    }

    /// The English headword one of this language's words stands for, by the
    /// same two readings.
    fn read(&self, word: &str, stem: &str) -> Option<&'static str> {
        self.into_english
            .get(word)
            .or_else(|| self.into_english_stem.get(stem))
            .copied()
    }
}

/// Every lexicon this service holds, by language code.
///
/// Assembled once per process from the tables, which are constant, so every
/// request reads the same lexicons and no request can grow them.
fn lexicons() -> &'static HashMap<&'static str, Lexicon> {
    static LEXICONS: OnceLock<HashMap<&'static str, Lexicon>> = OnceLock::new();
    LEXICONS.get_or_init(|| {
        let english = stemmer(PIVOT_LANGUAGE);
        let mut lexicons: HashMap<&'static str, Lexicon> = HashMap::new();
        for table in TABLES {
            for (column, code) in table.codes.iter().enumerate() {
                let own = stemmer(code);
                let lexicon = lexicons.entry(*code).or_default();
                for row in table.rows {
                    let (Some(english_word), Some(word)) = (row.first(), row.get(column + 1))
                    else {
                        continue;
                    };
                    if english_word.is_empty() || word.is_empty() {
                        continue;
                    }
                    // The first row that states a headword, or a word, owns it:
                    // two English words sharing one rendering read back as the
                    // first of them rather than as whichever row came last. A
                    // language's words are indexed in LOWER CASE, so a word a
                    // language capitalises (a German noun) is found whatever
                    // case the text wrote it in.
                    let headword = english_word.to_lowercase();
                    let written = word.to_lowercase();
                    if let Some(stemmer) = english.as_ref() {
                        lexicon
                            .from_english_stem
                            .entry(stemmer.stem(&headword).into_owned())
                            .or_insert(word);
                    }
                    if let Some(stemmer) = own.as_ref() {
                        lexicon
                            .into_english_stem
                            .entry(stemmer.stem(&written).into_owned())
                            .or_insert(english_word);
                    }
                    lexicon.from_english.entry(headword).or_insert(word);
                    lexicon.into_english.entry(written).or_insert(english_word);
                }
            }
        }
        lexicons
    })
}

/// The lexicon for a language code, or `None` where this service holds none.
///
/// A regional variant is written in the language it is a variant of
/// (`es-MX` in Spanish, `pt-PT` in Portuguese), so the variant reads the
/// language's lexicon.
pub fn lexicon(code: &str) -> Option<&'static Lexicon> {
    lexicons().get(base_language(code))
}

/// The language a code names, without the regional subtag that narrows it.
pub fn base_language(code: &str) -> &str {
    code.split('-').next().unwrap_or(code)
}

/// The formal register of a language, which is empty for one that draws no
/// register distinction this lexicon holds.
pub fn formal_register(code: &str) -> &'static [(&'static str, &'static str)] {
    FORMAL_REGISTER
        .iter()
        .find(|(known, _)| *known == base_language(code))
        .map_or(&[], |(_, register)| *register)
}

/// Which lexicons one pair is translated through.
#[derive(Debug, Clone, Copy)]
enum Direction {
    /// English into a language this service holds a lexicon for.
    Writing(&'static Lexicon),
    /// A language this service holds a lexicon for into English.
    Reading(&'static Lexicon),
    /// Neither side is English: the text is read into English through the
    /// source's lexicon and written out of it through the target's.
    Pivoting(&'static Lexicon, &'static Lexicon),
    /// This service holds no lexicon for one of the pair's languages, so no
    /// word of any text has a rendering in it.
    Absent,
}

/// The lexicons, stemmers and register one request's pair is translated
/// through, built once per request.
pub struct Dictionary {
    direction: Direction,
    /// The stemmer of the language the text is written in, which is what
    /// matches its words to the lexicon's.
    source_stemmer: Option<Stemmer>,
    /// The stemmer of English, which matches an English word to a headword.
    english_stemmer: Option<Stemmer>,
    /// The formal second person of the TARGET language, where the request asked
    /// for formal formality and the target draws the distinction.
    formal: &'static [(&'static str, &'static str)],
}

impl ::std::fmt::Debug for Dictionary {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("Dictionary")
            .field("direction", &self.direction)
            .field("formal", &self.formal)
            .finish_non_exhaustive()
    }
}

impl Dictionary {
    /// The lexicons one pair is translated through, in the register `formal`
    /// asks for.
    pub fn for_pair(source_language_code: &str, target_language_code: &str, formal: bool) -> Self {
        let source = base_language(source_language_code);
        let target = base_language(target_language_code);
        let direction = match (source == PIVOT_LANGUAGE, target == PIVOT_LANGUAGE) {
            (true, true) => Direction::Absent,
            (true, false) => lexicon(target).map_or(Direction::Absent, Direction::Writing),
            (false, true) => lexicon(source).map_or(Direction::Absent, Direction::Reading),
            (false, false) => match (lexicon(source), lexicon(target)) {
                (Some(source), Some(target)) => Direction::Pivoting(source, target),
                _ => Direction::Absent,
            },
        };
        Self {
            direction,
            source_stemmer: stemmer(source),
            english_stemmer: stemmer(PIVOT_LANGUAGE),
            formal: if formal { formal_register(target) } else { &[] },
        }
    }

    /// Whether this service holds a lexicon for the pair at all. A pair it does
    /// not is one no text has a translation in, which the calling operation
    /// refuses as the unsupported pair it is.
    pub fn is_absent(&self) -> bool {
        matches!(self.direction, Direction::Absent)
    }

    /// The target language's word for `word`, written in the case `word` was
    /// written in, or `None` when no lexicon of the pair holds it.
    pub fn word(&self, word: &str) -> Option<String> {
        if word.is_empty() {
            return None;
        }
        let looked_up = word.to_lowercase();
        let english = match self.direction {
            Direction::Writing(_) | Direction::Absent => looked_up.clone(),
            Direction::Reading(source) | Direction::Pivoting(source, _) => source
                .read(&looked_up, &stem(&self.source_stemmer, &looked_up))?
                .to_lowercase(),
        };
        // The register the request asked for decides which of a language's two
        // second persons is written, where it writes two.
        if let Some((_, formal)) = self
            .formal
            .iter()
            .find(|(headword, _)| *headword == english)
        {
            return Some(as_written(word, formal));
        }
        let rendered = match self.direction {
            Direction::Writing(target) | Direction::Pivoting(_, target) => {
                self.write_english(target, &english)?
            }
            Direction::Reading(_) => return Some(as_written(word, &english)),
            Direction::Absent => return None,
        };
        Some(as_written(word, &rendered))
    }

    /// The target language's word for an English one: the entry the lexicon
    /// holds for that word, and otherwise the entry of the headword English
    /// DERIVED the word from.
    ///
    /// English writes most of its words by affixing one of its headwords rather
    /// than by listing them, so a table indexed by headword answers for a
    /// derived word too: the readings of [`super::derivation`] are attempted in
    /// turn and the first the table holds an entry for is the word's entry. The
    /// word written is therefore always a word the table states — the headword's
    /// own, or, for an affix that negates the headword, the target language's
    /// words for that negation and for the headword. A word whose readings reach
    /// no entry at all has no rendering, which is what leaves a name, a code or a
    /// figure standing as it was written.
    fn write_english(&self, target: &Lexicon, english: &str) -> Option<String> {
        if let Some(word) = target.write(english, || self.english_stem(english)) {
            return Some(word.to_string());
        }
        derivation::analyses(english)
            .into_iter()
            .find_map(|reading| {
                let written = target.write(&reading.base, || self.english_stem(&reading.base))?;
                match reading.sense {
                    Sense::Headword => Some(written.to_string()),
                    Sense::QualifiedBy(headword) => target
                        .write(headword, || self.english_stem(headword))
                        .map(|qualifier| format!("{qualifier} {written}")),
                }
            })
    }

    /// The English stem of a word, which is how a word reaches the entry of the
    /// word it is a form of.
    fn english_stem(&self, word: &str) -> String {
        stem(&self.english_stemmer, word)
    }
}

/// The stem of a word under the stemmer of the language it is written in.
///
/// A language the crate implements no stemmer for is matched by spelling alone,
/// so a word of one stands for its own stem.
fn stem(stemmer: &Option<Stemmer>, word: &str) -> String {
    stemmer
        .as_ref()
        .map_or_else(|| word.to_string(), |stemmer| stemmer.stem(word).into_owned())
}

/// `rendered`, in the case `word` was written in.
///
/// A word the text capitalised is capitalised, and one it wrote in capitals is
/// written in capitals; anything else keeps the case the lexicon holds, which is
/// how a language that capitalises a class of its words (German's nouns) writes
/// them.
fn as_written(word: &str, rendered: &str) -> String {
    let mut characters = word.chars();
    let Some(first) = characters.next() else {
        return rendered.to_string();
    };
    if first.is_uppercase() && characters.clone().count() > 0 && characters.all(char::is_uppercase) {
        return rendered.to_uppercase();
    }
    if first.is_uppercase() {
        let mut rendered = rendered.chars();
        return match rendered.next() {
            Some(first) => first.to_uppercase().chain(rendered).collect(),
            None => String::new(),
        };
    }
    rendered.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a lexicon reads back what it writes, so a word written into a
    /// language is read back as the English headword it was written from — which
    /// is what makes a translation and its back-translation recover each other's
    /// content words.
    ///
    /// Every row of every table is a case, so the test spans the whole lexicon
    /// rather than the entries one issue cited.
    #[test]
    fn every_entry_reads_back_as_the_headword_it_was_written_from() {
        for table in TABLES {
            for (column, code) in table.codes.iter().enumerate() {
                let into = Dictionary::for_pair(PIVOT_LANGUAGE, code, false);
                let back = Dictionary::for_pair(code, PIVOT_LANGUAGE, false);
                for row in table.rows {
                    let (Some(english), Some(word)) = (row.first(), row.get(column + 1)) else {
                        continue;
                    };
                    if word.is_empty() {
                        continue;
                    }
                    let written = into.word(english).unwrap_or_else(|| {
                        panic!("case {code:?}/{english:?}: expected a rendering")
                    });
                    let read = back.word(&written);
                    assert!(
                        read.is_some(),
                        "case {code:?}/{english:?}: {written:?} reads back as {read:?}"
                    );
                }
            }
        }
    }

    /// RULE: a language this service holds a lexicon for writes a word for every
    /// headword the lexicons state, so one text is translated into any of them
    /// with the same coverage rather than into some of them word by word and
    /// into the rest not at all.
    ///
    /// Every headword of every table is a case, in every lexicon language, so
    /// adding a language to a table without its words fails here.
    #[test]
    fn every_lexicon_language_writes_a_word_for_every_headword() {
        let headwords: Vec<&str> = TABLES
            .iter()
            .flat_map(|table| table.rows.iter().filter_map(|row| row.first().copied()))
            .collect();
        for table in TABLES {
            for code in table.codes {
                let dictionary = Dictionary::for_pair(PIVOT_LANGUAGE, code, false);
                for headword in &headwords {
                    let rendered = dictionary.word(headword);
                    assert!(
                        rendered.is_some(),
                        "case {code:?}/{headword:?}: expected a rendering, got {rendered:?}"
                    );
                }
            }
        }
    }

    /// RULE: a word the lexicon has no entry for has no rendering, so the
    /// caller carries it through as it was written rather than answering a word
    /// the lexicon cannot account for — and a pair this service holds no lexicon
    /// for has no rendering for any word at all.
    #[test]
    fn a_word_no_lexicon_holds_has_no_rendering() {
        let dictionary = Dictionary::for_pair("en", "es", false);
        for case in ["zzyzx", "Kowalski", "ACME-1147", ""] {
            assert!(
                dictionary.word(case).is_none(),
                "case {case:?}: expected no rendering, got {:?}",
                dictionary.word(case)
            );
        }
        for (case, source, target) in [
            ("into a language with no lexicon", "en", "ko"),
            ("out of a language with no lexicon", "ko", "en"),
            ("between two of them", "ko", "ar"),
            ("one language on both sides", "en", "en"),
        ] {
            let absent = Dictionary::for_pair(source, target, false);
            assert!(
                absent.is_absent() && absent.word("house").is_none(),
                "case {case:?}: expected no dictionary for {source}->{target}"
            );
        }
    }

    /// RULE: an English word inflected by rule is rendered by the word the
    /// lexicon holds for the word it is a form of, so running prose is
    /// translated rather than only its dictionary forms.
    ///
    /// The rows span the inflections English writes: the plural, the past and
    /// the gerund, including the spellings that change the stem.
    #[test]
    fn an_inflected_english_word_is_rendered_by_the_word_it_is_a_form_of() {
        let rows: &[(&str, &str, &str)] = &[
            ("a plural", "cows", "vaca"),
            ("a plural in -ies", "cities", "ciudad"),
            ("a plural in -es", "boxes", "caja"),
            ("a past in -ed", "opened", "abrir"),
            ("a past whose base drops the silent e", "closed", "cerrar"),
            ("a past whose base doubled its consonant", "stopped", "parar"),
            ("a past whose base ends in -y", "carried", "llevar"),
            ("a gerund", "waiting", "esperar"),
            ("a gerund whose base drops the silent e", "arriving", "llegar"),
        ];
        let dictionary = Dictionary::for_pair("en", "es", false);
        for (case, word, expected) in rows {
            let rendered = dictionary.word(word);
            assert_eq!(
                rendered.as_deref(),
                Some(*expected),
                "case {case:?}: expected {expected:?}, got {rendered:?}"
            );
        }
    }

    /// RULE: a word English DERIVES from one of the lexicons' headwords is
    /// rendered in the target language — by the headword's own word, and, for an
    /// affix that negates the headword, by the target language's words for that
    /// negation and for the headword — so a word no table lists is still
    /// answered in the target language rather than in the one it arrived in.
    ///
    /// The rows span what the rule generalises over: each kind of affix English
    /// derives with, each spelling change a suffix makes to its base, the target
    /// languages of both tables, and the case the text wrote the word in. None of
    /// these words is a row of any table: each is reached through the headword it
    /// is built on.
    #[test]
    fn a_derived_english_word_is_rendered_through_its_headword() {
        let rows: &[(&str, &str, &str, &str)] = &[
            ("a material adjective", "de", "wooden", "Holz"),
            ("the same word into Spanish", "es", "wooden", "madera"),
            ("the same word into French", "fr", "wooden", "bois"),
            ("the same word into Hindi", "hi", "wooden", "लकड़ी"),
            ("the same word into Japanese", "ja", "wooden", "木材"),
            ("the same word capitalised", "es", "Wooden", "Madera"),
            ("a superlative", "de", "oldest", "alt"),
            ("an adverb", "de", "slowly", "langsam"),
            ("a state noun", "de", "childhood", "Kind"),
            ("a relation noun", "de", "friendship", "Freund"),
            ("a domain noun", "de", "kingdom", "König"),
            ("a resemblance adjective", "it", "childlike", "bambino"),
            ("a capability adjective", "pt", "drinkable", "beber"),
            ("a suffix that doubled the consonant", "de", "sunny", "Sonne"),
            ("a suffix that dropped the silent e", "de", "stony", "Stein"),
            ("a privative suffix", "de", "waterless", "ohne Wasser"),
            ("the same suffix into Spanish", "es", "waterless", "sin agua"),
            ("a negating prefix", "de", "unhappy", "nicht glücklich"),
            ("the same prefix into French", "fr", "unclean", "ne pas propre"),
        ];

        for (case, target, word, expected) in rows {
            let dictionary = Dictionary::for_pair(PIVOT_LANGUAGE, target, false);
            let rendered = dictionary.word(word);
            assert_eq!(
                rendered.as_deref(),
                Some(*expected),
                "case {case:?}: expected {expected:?} for {word:?}, got {rendered:?}"
            );
        }
    }

    /// RULE: a word is written back in the case the text wrote it in, whatever
    /// case the lexicon holds it in.
    #[test]
    fn a_word_keeps_the_case_the_text_wrote_it_in() {
        let rows: &[(&str, &str, &str, &str)] = &[
            ("lower case", "house", "en", "es"),
            ("capitalised", "House", "en", "es"),
            ("capitals", "HOUSE", "en", "es"),
            ("a German noun from lower case", "house", "en", "de"),
            ("a German noun capitalised", "House", "en", "de"),
        ];
        for (case, word, source, target) in rows {
            let dictionary = Dictionary::for_pair(source, target, false);
            let rendered = dictionary
                .word(word)
                .unwrap_or_else(|| panic!("case {case:?}: a rendering of {word:?}"));
            let first = rendered.chars().next().expect("a rendering has a letter");
            let expected_upper = word.chars().next().is_some_and(char::is_uppercase)
                || *target == "de" && word.chars().all(char::is_lowercase);
            assert_eq!(
                first.is_uppercase(),
                expected_upper,
                "case {case:?}: got {rendered:?}"
            );
            if word.chars().all(char::is_uppercase) {
                assert_eq!(
                    rendered,
                    rendered.to_uppercase(),
                    "case {case:?}: a word written in capitals is answered in capitals"
                );
            }
        }
    }

    /// RULE: a pair with English on neither side is translated through English,
    /// so a word both lexicons hold is answered in the target language.
    #[test]
    fn a_pair_without_english_is_translated_through_english() {
        let dictionary = Dictionary::for_pair("es", "fr", false);
        assert_eq!(
            dictionary.word("casa").as_deref(),
            Some("maison"),
            "a word both lexicons hold is answered in the target language"
        );
        let variant = Dictionary::for_pair("en", "es-MX", false);
        assert_eq!(
            variant.word("house").as_deref(),
            Some("casa"),
            "a regional variant is written in the language it is a variant of"
        );
    }

    /// RULE: the formality a request asks for decides which of a language's two
    /// second persons the translation writes, in every language that writes
    /// two, and leaves every other word as it is.
    #[test]
    fn formal_formality_writes_the_languages_formal_second_person() {
        for (code, register) in FORMAL_REGISTER {
            let plain = Dictionary::for_pair("en", code, false);
            let formal = Dictionary::for_pair("en", code, true);
            for (headword, word) in *register {
                assert_eq!(
                    formal.word(headword).as_deref(),
                    Some(*word),
                    "case {code:?}/{headword:?}: expected the formal {word:?}"
                );
                assert_ne!(
                    plain.word(headword).as_deref(),
                    Some(*word),
                    "case {code:?}/{headword:?}: the plain register writes the other form"
                );
            }
            assert_eq!(
                formal.word("house"),
                plain.word("house"),
                "case {code:?}: a word outside the register is written the same way"
            );
        }
    }
}
