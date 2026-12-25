// SPDX-License-Identifier: CC0-1.0

//! How recognised speech is WRITTEN: the convention a transcript spells a spoken number
//! with.
//!
//! THE RULE: a transcript is written text, not a spelling of the sounds, so a number the
//! audio speaks is written the way the language writes that number. Amazon Transcribe
//! documents the convention for English: a cardinal number of ten or more is written in
//! digits ("Numbers are transcribed as digits ... cardinal numbers above ten"), and a
//! number dictated as a SEQUENCE of digits — a telephone number, an account number, a PIN —
//! is written as those digits in order. Below ten a cardinal spoken on its own stays a
//! word, which is the same convention written English follows.
//!
//! WHAT IS WRITTEN AND WHAT IS NOT: only the number words, and only in the language whose
//! convention this is ([`WRITTEN_NUMBER_LANGUAGE`]). A run of them becomes ONE token of the
//! transcript, spoken over the stretch of audio the whole run was spoken over, because the
//! number is one written word however many words it was said as — which is what makes a
//! dictated telephone number one item a later layer can recognise as one
//! ([`super::redacted_speech`]). Everything else reaches the transcript as the audio
//! carried it: nothing here translates, corrects or punctuates a word.

use super::*;

/// The language whose number-writing convention this module applies, as a primary
/// language subtag ([`primary_subtag`]).
///
/// The convention is a property of the LANGUAGE the transcript is written in, so it is
/// applied to the language it was documented for and to no other: a transcript of speech in
/// a language whose convention this emulator does not hold is written as the audio carried
/// it.
pub const WRITTEN_NUMBER_LANGUAGE: &str = "en";

/// The smallest cardinal that is written in digits rather than as a word.
///
/// Amazon Transcribe writes "cardinal numbers above ten" in digits, so a number spoken as
/// one word below it ("two", "nine") is written as that word.
const SMALLEST_WRITTEN_IN_DIGITS: u64 = 10;

/// `speech`, written as a transcript of `language` spells it: every utterance in audio
/// order, with each run of number words written as the number it names.
///
/// A language this module holds no convention for is written exactly as the audio carried
/// it.
pub fn as_written(language: Option<&str>, speech: Vec<SpokenUtterance>) -> Vec<SpokenUtterance> {
    let writes_numbers = language.is_some_and(|language| {
        primary_subtag(&language.trim().to_ascii_lowercase()) == WRITTEN_NUMBER_LANGUAGE
    });
    if !writes_numbers {
        return speech;
    }
    speech
        .into_iter()
        .map(|utterance| SpokenUtterance {
            words: written_words(&utterance.words),
            ..utterance
        })
        .collect()
}

/// `words`, with each run of number words replaced by the one token the number is written
/// as.
fn written_words(words: &[SpokenWord]) -> Vec<SpokenWord> {
    let mut written: Vec<SpokenWord> = Vec::with_capacity(words.len());
    let mut at = 0usize;
    while at < words.len() {
        let run = run_of_number_words(&words[at..]);
        if run == 0 {
            written.push(words[at].clone());
            at += 1;
            continue;
        }
        let spoken = &words[at..at + run];
        match written_number(spoken) {
            // The number is ONE written word, spoken over the stretch of audio the whole
            // run was spoken over.
            Some(text) => written.push(SpokenWord {
                text,
                start_ms: spoken[0].start_ms,
                end_ms: spoken[run - 1].end_ms,
            }),
            // A run of number words that names no number this convention can write (a
            // scale with nothing to scale, a reading no composition covers) is left as the
            // audio carried it rather than written as something else.
            None => written.extend(spoken.iter().cloned()),
        }
        at += run;
    }
    written
}

/// How many of the words at the front of `words` are number words.
fn run_of_number_words(words: &[SpokenWord]) -> usize {
    words
        .iter()
        .take_while(|word| number_word(&word.text).is_some())
        .count()
}

/// What one word of a spoken number is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NumberWord {
    /// A single digit, which is also what a digit SEQUENCE is spelled with.
    Digit(u8),
    /// A cardinal below one hundred that is not a single digit (`eleven`, `forty`).
    Cardinal(u64),
    /// A multiplier a cardinal is scaled by (`hundred`, `thousand`).
    Scale(u64),
}

/// The number word `word` is, or `None` for a word that is not one.
///
/// The catalog is the English cardinal number words (English number names, as any
/// dictionary of the language lists them); `oh` is the digit zero, which is how a digit
/// sequence is commonly read out.
fn number_word(word: &str) -> Option<NumberWord> {
    let word = word
        .trim_matches(|character: char| !character.is_alphanumeric())
        .to_ascii_lowercase();
    Some(match word.as_str() {
        "zero" | "oh" | "nought" => NumberWord::Digit(0),
        "one" => NumberWord::Digit(1),
        "two" => NumberWord::Digit(2),
        "three" => NumberWord::Digit(3),
        "four" => NumberWord::Digit(4),
        "five" => NumberWord::Digit(5),
        "six" => NumberWord::Digit(6),
        "seven" => NumberWord::Digit(7),
        "eight" => NumberWord::Digit(8),
        "nine" => NumberWord::Digit(9),
        "ten" => NumberWord::Cardinal(10),
        "eleven" => NumberWord::Cardinal(11),
        "twelve" => NumberWord::Cardinal(12),
        "thirteen" => NumberWord::Cardinal(13),
        "fourteen" => NumberWord::Cardinal(14),
        "fifteen" => NumberWord::Cardinal(15),
        "sixteen" => NumberWord::Cardinal(16),
        "seventeen" => NumberWord::Cardinal(17),
        "eighteen" => NumberWord::Cardinal(18),
        "nineteen" => NumberWord::Cardinal(19),
        "twenty" => NumberWord::Cardinal(20),
        "thirty" => NumberWord::Cardinal(30),
        "forty" => NumberWord::Cardinal(40),
        "fifty" => NumberWord::Cardinal(50),
        "sixty" => NumberWord::Cardinal(60),
        "seventy" => NumberWord::Cardinal(70),
        "eighty" => NumberWord::Cardinal(80),
        "ninety" => NumberWord::Cardinal(90),
        "hundred" => NumberWord::Scale(100),
        "thousand" => NumberWord::Scale(1_000),
        "million" => NumberWord::Scale(1_000_000),
        "billion" => NumberWord::Scale(1_000_000_000),
        _ => return None,
    })
}

/// The token a run of number words is written as, or `None` where the convention leaves
/// the words as they were spoken: a single cardinal below ten, and a run that names no
/// number.
fn written_number(spoken: &[SpokenWord]) -> Option<String> {
    let words: Vec<NumberWord> = spoken
        .iter()
        .map(|word| number_word(&word.text))
        .collect::<Option<Vec<NumberWord>>>()?;
    // A number dictated digit by digit is written as those digits in order, which is what
    // makes a telephone number the digits that were spoken rather than their sum.
    if words.len() > 1
        && words
            .iter()
            .all(|word| matches!(word, NumberWord::Digit(_)))
    {
        return Some(
            words
                .iter()
                .map(|word| match word {
                    NumberWord::Digit(digit) => char::from(b'0' + digit),
                    _ => '0',
                })
                .collect(),
        );
    }
    let value = composed_number(&words)?;
    (value >= SMALLEST_WRITTEN_IN_DIGITS).then(|| value.to_string())
}

/// The number the cardinal words `words` name together, or `None` for a reading this
/// composition does not cover (a scale with nothing before it to scale, a value past what
/// the arithmetic holds).
///
/// The composition English cardinals are read with: the words before a scale name how many
/// of it there are, and the parts are added — `forty two` is 42, `three hundred` is 300,
/// `two thousand five` is 2005.
fn composed_number(words: &[NumberWord]) -> Option<u64> {
    let mut total = 0u64;
    let mut part = 0u64;
    let mut counted = false;
    for word in words {
        match word {
            NumberWord::Digit(digit) => {
                part = part.checked_add(u64::from(*digit))?;
                counted = true;
            }
            NumberWord::Cardinal(value) => {
                part = part.checked_add(*value)?;
                counted = true;
            }
            // A scale with no count before it would be the scale spoken on its own
            // ("hundred"), which names no number.
            NumberWord::Scale(_) if !counted => return None,
            NumberWord::Scale(scale) if *scale == 100 => {
                part = part.checked_mul(*scale)?;
            }
            NumberWord::Scale(scale) => {
                total = total.checked_add(part.checked_mul(*scale)?)?;
                part = 0;
                counted = false;
            }
        }
    }
    total.checked_add(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One utterance of `words`, timed a word every 400 ms.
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

    /// The transcript text of `words` once written as `language` spells it.
    fn written(language: Option<&str>, words: &[&str]) -> String {
        transcript_text(&as_written(language, vec![utterance(words)]))
    }

    /// RULE: a spoken cardinal of ten or more is written in digits, a number dictated as a
    /// sequence of digits is written as those digits, and everything else reaches the
    /// transcript as it was spoken.
    ///
    /// The rows differ along what the rule generalises over: how many words the number is
    /// spoken as, how large it is, whether it is dictated digit by digit, where in the
    /// sentence it sits, and whether there is a number at all.
    #[test]
    fn a_spoken_number_is_written_the_way_the_language_writes_it() {
        let rows: &[(&str, &[&str], &str)] = &[
            (
                "a number dictated digit by digit",
                &[
                    "my", "number", "is", "two", "zero", "six", "five", "five", "five", "zero",
                    "one", "four", "seven",
                ],
                "my number is 2065550147",
            ),
            (
                "a cardinal spoken as a scale",
                &["take", "five", "hundred", "milligrams"],
                "take 500 milligrams",
            ),
            (
                "a two-word cardinal below a hundred",
                &["she", "is", "forty", "two"],
                "she is 42",
            ),
            (
                "a cardinal of exactly ten",
                &["ten", "patients", "waited"],
                "10 patients waited",
            ),
            (
                "a single cardinal below ten, which stays a word",
                &["she", "has", "two", "dogs"],
                "she has two dogs",
            ),
            (
                "a larger composed cardinal",
                &["two", "thousand", "twenty", "four", "forms"],
                "2024 forms",
            ),
            (
                "no number at all",
                &["the", "kite", "drifted", "above", "the", "harbor"],
                "the kite drifted above the harbor",
            ),
            (
                "a figure already written as digits",
                &["take", "500", "milligrams"],
                "take 500 milligrams",
            ),
            (
                "a scale spoken on its own, which names no number",
                &["a", "hundred", "and", "more"],
                "a hundred and more",
            ),
            (
                "digits read with oh for zero",
                &["extension", "four", "oh", "two"],
                "extension 402",
            ),
        ];
        for (case, words, expected) in rows {
            let actual = written(Some("en-US"), words);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the convention belongs to the LANGUAGE the transcript is written in, so
    /// speech in a language this emulator holds no convention for is written as the audio
    /// carried it.
    #[test]
    fn another_language_is_written_as_the_audio_carried_it() {
        let words = &["zwei", "null", "sechs", "five", "hundred"];
        for (case, language) in [
            ("a language with no convention here", Some("de-DE")),
            ("a job whose language is not known", None),
        ] {
            let actual = written(language, words);
            assert_eq!(
                actual,
                words.join(" "),
                "case {case:?}: expected the words as spoken, got {actual:?}"
            );
        }
    }

    /// RULE: a written number is ONE token spoken over the stretch of audio the whole run
    /// was spoken over, so the times of the transcript still bound the audio its words came
    /// from.
    #[test]
    fn a_written_number_spans_the_audio_its_words_were_spoken_over() {
        let spoken = utterance(&["call", "two", "zero", "six", "now"]);
        let first_digit = spoken.words[1].start_ms;
        let last_digit = spoken.words[3].end_ms;
        let written = as_written(Some("en-US"), vec![spoken]);
        let number = written[0]
            .words
            .iter()
            .find(|word| word.text == "206")
            .expect("the digits are written as one token");
        assert_eq!(
            (number.start_ms, number.end_ms),
            (first_digit, last_digit),
            "expected the stretch the digits were spoken over, got {number:?}"
        );
    }
}
