// SPDX-License-Identifier: CC0-1.0

//! How a word English DERIVES from another word is read back to the word it is
//! built on, so the lexicon answers for it.
//!
//! The lexicons ([`super::bilingual`]) are indexed by headword, and English
//! writes far more words than any table lists headwords: it BUILDS them from its
//! headwords by affixation, which is a rule of the language rather than a
//! vocabulary — `wooden` from `wood`, `slowly` from `slow`, `kingdom` from
//! `king`, `homeless` from `home`. A word built that way is still the headword's
//! word, so a translation renders it: this module reads it back to the headword,
//! the lexicon answers for that headword, and the word the answer carries is
//! therefore a word the table states rather than anything synthesised — and
//! never the source language's own word carried through.
//!
//! It is the derivational half of what the Snowball stemmer the lexicon already
//! matches by does for inflection. The stemmer reduces the forms a word is
//! INFLECTED in — the plural, the past, the gerund — but leaves most of the
//! suffixes English derives NEW words with, which is why a text using one would
//! otherwise reach no entry at all and be written in the language it arrived in.
//!
//! Two kinds of affix are read, because the answer cannot treat them alike:
//!
//! * One that qualifies the headword without contradicting it ([`Sense::Headword`])
//!   is answered by the headword's own word, which is the compromise the lexicon
//!   already makes for an inflected form: the one form the table holds stands for
//!   the headword in every form of it.
//! * One that NEGATES what it attaches to ([`Sense::QualifiedBy`]) is answered by
//!   the target language's own word for that negation together with the
//!   headword's word, because the headword's word alone would state the opposite
//!   of what the text says.
//!
//! An affix whose base is a headword no table holds is not a reading at all: a
//! word this analysis resolves to nothing has no rendering, and is carried
//! through the way a name, a code or a figure is.

/// What the target language writes for a word built with one of English's
/// derivational affixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sense {
    /// The headword's own word in the target language.
    Headword,
    /// The target language's word for this English headword, written before the
    /// headword's word.
    QualifiedBy(&'static str),
}

/// One reading of a word: the headword spelling it may be built on, and what the
/// affix it was built with makes of that headword's word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Analysis {
    /// The headword spelling to look up.
    pub base: String,
    /// What the target language writes for the affix.
    pub sense: Sense,
}

/// The suffixes English derives a word with, longest first, each shown by the
/// word it builds.
///
/// They are the productive derivational suffixes of English that the Snowball
/// stemmer does not itself reduce: a suffix the stemmer already strips needs no
/// row here, since the lexicon's stem index finds its base. A suffix that
/// NEGATES its base is the one kind answered with a word of its own.
const SUFFIXES: &[(&str, Sense)] = &[
    // `homewards`, `northwards`.
    ("wards", Sense::Headword),
    // `homeward`.
    ("ward", Sense::Headword),
    // `kindness`.
    ("ness", Sense::Headword),
    // `homeless`, `waterless`: the base is what the word says there is none of.
    ("less", Sense::QualifiedBy("without")),
    // `childlike`.
    ("like", Sense::Headword),
    // `childhood`.
    ("hood", Sense::Headword),
    // `friendship`.
    ("ship", Sense::Headword),
    // `topmost`.
    ("most", Sense::Headword),
    // `otherwise`, `clockwise`.
    ("wise", Sense::Headword),
    // `drinkable`.
    ("able", Sense::Headword),
    // `sensible`.
    ("ible", Sense::Headword),
    // `hopeful`.
    ("ful", Sense::Headword),
    // `greenish`.
    ("ish", Sense::Headword),
    // `kingdom`.
    ("dom", Sense::Headword),
    // `oldest`.
    ("est", Sense::Headword),
    // `slowly`.
    ("ly", Sense::Headword),
    // `wooden`, `golden`: made of what the base names.
    ("en", Sense::Headword),
    // `baker`: the one who does what the base names.
    ("er", Sense::Headword),
    // `sunny`, `stony`: having what the base names.
    ("y", Sense::Headword),
];

/// The prefixes English derives a word with, longest first.
///
/// Only the ones whose base keeps its own spelling are read, and only where what
/// the prefix does to the base can be said in the target language's own words:
/// `un-` negates, so the answer says so.
const PREFIXES: &[(&str, Sense)] = &[
    // `unhappy`, `unclean`.
    ("un", Sense::QualifiedBy("not")),
];

/// The fewest characters a headword spelling this analysis proposes may have.
///
/// Below it an affix has eaten the word rather than been taken off it, and what
/// is left is a fragment that could only reach an entry by accident.
const MIN_BASE_CHARS: usize = 3;

/// The headword spellings `word` — written in lower case, as the lexicon is
/// indexed — could be derived from, in the order they are to be attempted.
///
/// Every affix the word is actually written with contributes its readings, so a
/// word carrying none of them proposes nothing and costs one pass over the
/// table. A reading is proposed, not asserted: the caller keeps the first one
/// the lexicon holds an entry for, and a word whose readings reach no entry has
/// no rendering.
pub fn analyses(word: &str) -> Vec<Analysis> {
    let mut readings: Vec<Analysis> = Vec::new();
    for (letters, sense) in SUFFIXES {
        if let Some(base) = word.strip_suffix(letters) {
            propose(base, *sense, true, &mut readings);
        }
    }
    for (letters, sense) in PREFIXES {
        if let Some(base) = word.strip_prefix(letters) {
            propose(base, *sense, false, &mut readings);
        }
    }
    readings
}

/// Propose what `base` could be spelled as once the affix is off it.
///
/// `respell` asks for the three regular spelling changes English makes when it
/// SUFFIXES a word, which have to be undone to reach the headword: the silent
/// `e` the suffix dropped (`stony` from `stone`), the final consonant it doubled
/// (`sunny` from `sun`), and the `y` it wrote as `i` (`happily` from `happy`). A
/// prefix changes the spelling of nothing, so its base is proposed as it stands.
fn propose(base: &str, sense: Sense, respell: bool, readings: &mut Vec<Analysis>) {
    let mut spellings: Vec<String> = vec![base.to_string()];
    if respell {
        spellings.push(format!("{base}e"));
        if let Some(single) = undoubled(base) {
            spellings.push(single.to_string());
        }
        if let Some(stem) = base.strip_suffix('i') {
            spellings.push(format!("{stem}y"));
        }
    }
    for spelling in spellings {
        if spelling.chars().count() < MIN_BASE_CHARS
            || readings.iter().any(|reading| reading.base == spelling)
        {
            continue;
        }
        readings.push(Analysis {
            base: spelling,
            sense,
        });
    }
}

/// `base` with the final consonant a suffix doubled written once (`sunn` as
/// `sun`), or `None` where its last two letters are not one consonant twice.
fn undoubled(base: &str) -> Option<&str> {
    let mut letters = base.chars().rev();
    let last = letters.next()?;
    let before = letters.next()?;
    (last == before && last.is_alphabetic() && !is_vowel(last))
        .then(|| &base[..base.len() - last.len_utf8()])
}

/// Whether a letter is one of the five English writes its vowels with.
fn is_vowel(letter: char) -> bool {
    matches!(letter, 'a' | 'e' | 'i' | 'o' | 'u')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a word written with one of English's derivational affixes proposes
    /// the headword it is built on, undoing the spelling change the affix made;
    /// a word written with none proposes nothing.
    ///
    /// The rows span what the analysis generalises over: each kind of affix, each
    /// of the three spelling changes a suffix makes, and a word that carries no
    /// affix at all.
    #[test]
    fn a_derived_word_proposes_the_headword_it_is_built_on() {
        /// One case: the word, and the headword and sense it must propose, or
        /// nothing where the word carries no affix this analysis reads.
        struct Row {
            case: &'static str,
            word: &'static str,
            expected: Option<(&'static str, Sense)>,
        }

        /// A case that proposes a headword.
        fn proposing(case: &'static str, word: &'static str, base: &'static str, sense: Sense) -> Row {
            Row {
                case,
                word,
                expected: Some((base, sense)),
            }
        }

        let rows = [
            proposing("a material adjective", "wooden", "wood", Sense::Headword),
            proposing("an agent noun", "baker", "bake", Sense::Headword),
            proposing("an adverb", "slowly", "slow", Sense::Headword),
            proposing("a quality noun", "kindness", "kind", Sense::Headword),
            proposing("a state noun", "childhood", "child", Sense::Headword),
            proposing("a relation noun", "friendship", "friend", Sense::Headword),
            proposing("a domain noun", "kingdom", "king", Sense::Headword),
            proposing(
                "a resemblance adjective",
                "childlike",
                "child",
                Sense::Headword,
            ),
            proposing("a superlative", "oldest", "old", Sense::Headword),
            proposing("a direction", "homeward", "home", Sense::Headword),
            proposing(
                "the same with its plural s",
                "homewards",
                "home",
                Sense::Headword,
            ),
            proposing("a manner adverb", "otherwise", "other", Sense::Headword),
            proposing(
                "a capability adjective",
                "drinkable",
                "drink",
                Sense::Headword,
            ),
            proposing(
                "a privative suffix",
                "waterless",
                "water",
                Sense::QualifiedBy("without"),
            ),
            proposing(
                "a negating prefix",
                "unhappy",
                "happy",
                Sense::QualifiedBy("not"),
            ),
            proposing(
                "a suffix that doubled the consonant",
                "sunny",
                "sun",
                Sense::Headword,
            ),
            proposing(
                "a suffix that dropped the silent e",
                "stony",
                "stone",
                Sense::Headword,
            ),
            proposing(
                "a suffix that wrote the y as i",
                "happily",
                "happy",
                Sense::Headword,
            ),
            Row {
                case: "a word carrying no affix",
                word: "bridge",
                expected: None,
            },
            Row {
                case: "a word an affix would eat whole",
                word: "my",
                expected: None,
            },
        ];

        for Row {
            case,
            word,
            expected,
        } in &rows
        {
            let readings = analyses(word);
            match expected {
                Some((base, sense)) => {
                    let found = readings
                        .iter()
                        .find(|reading| reading.base == *base)
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: expected {base:?} among {readings:?}")
                        });
                    assert_eq!(
                        found.sense, *sense,
                        "case {case:?}: expected {sense:?}, got {:?}",
                        found.sense
                    );
                }
                None => assert!(
                    readings.is_empty(),
                    "case {case:?}: expected no reading, got {readings:?}"
                ),
            }
        }
    }

    /// RULE: every spelling an analysis proposes is long enough to be a headword
    /// and is proposed once, so one word never asks the lexicon the same
    /// question twice.
    #[test]
    fn a_proposed_spelling_is_long_enough_and_proposed_once() {
        for word in [
            "wooden", "happily", "sunny", "unhappy", "waterless", "homewards", "stony", "my",
            "able", "ly", "y", "",
        ] {
            let readings = analyses(word);
            for reading in &readings {
                assert!(
                    reading.base.chars().count() >= MIN_BASE_CHARS,
                    "case {word:?}: {reading:?} is shorter than a headword"
                );
                assert_eq!(
                    readings
                        .iter()
                        .filter(|other| other.base == reading.base)
                        .count(),
                    1,
                    "case {word:?}: {reading:?} is proposed more than once in {readings:?}"
                );
            }
        }
    }
}
