// SPDX-License-Identifier: CC0-1.0

//! A key phrase is a phrase of ONE sentence of the document.
//!
//! The rule: `KeyPhrase.BeginOffset` and `KeyPhrase.EndOffset` are "the zero-based
//! offset from the beginning of the source text to the first/last character in the key
//! phrase", so the span a phrase is reported with is the span that phrase occupies — and
//! a phrase belongs to one sentence, so the run of material a phrase is chunked out of
//! ends where its sentence ends. A document ends a sentence with a mark or with a LINE
//! BREAK; the mark is a token of its own and the line break is not, so a phrase that
//! would otherwise run on reaches across the break and comes back as one span covering
//! text from two sentences, with the phrases behind it missing from the list.
//!
//! The rows differ along how the document separates its sentences (a mark, a line break,
//! nothing), along how many lines it is written as, and along the language, since a
//! language the part-of-speech tagger has a lexicon for is read by the noun-phrase
//! chunker and every other language by the content-run extractor — the rule holds of
//! both. The last pair is the control: the same words on ONE line are the one phrase
//! they are, so it is the break that bounds the phrase rather than the words.

use serde_json::json;

use crate::comprehend_client::Comprehend;
// A reported phrase is read the ONE way the suite asserting phrase BOUNDARIES reads it,
// rather than with a second copy of the extraction.
use crate::phrase_boundaries_capitals_and_mention_mixed::{assert_phrase_spans, phrases_of};

/// `(case, language, document, the phrases the answer must hold, in document order)`.
type Row = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);

const ROWS: &[Row] = &[
    (
        "a nominal run written across two lines",
        "en",
        "river stone\nriver stone",
        &["river stone", "river stone"],
    ),
    (
        // The control: the same words on one line are one run, so the phrase really is
        // bounded by the break rather than by the words.
        "the same words on one line",
        "en",
        "river stone river stone",
        &["river stone river stone"],
    ),
    (
        "a list written as lines",
        "en",
        "harbor ferry\nairport shuttle service\ndata analytics",
        &["harbor ferry", "airport shuttle service", "data analytics"],
    ),
    (
        // A mark closes the sentence instead, which the chunker has always been bounded
        // by: both rows report one phrase per sentence.
        "sentences closed with a mark",
        "en",
        "The harbor ferry leaves at noon. The airport shuttle arrives late.",
        &["The harbor ferry", "noon", "The airport shuttle"],
    ),
    (
        "sentences closed with a line break",
        "en",
        "The harbor ferry leaves at noon\nThe airport shuttle arrives late",
        &["The harbor ferry", "noon", "The airport shuttle"],
    ),
    (
        // A conjunction the document leaves at the END of a line: the coordination rule
        // joins two bare common-noun phrases into one, and it may not join them across
        // the sentence the break closed.
        "a conjunction at the end of a line",
        "en",
        "harbor ferry and\nairport shuttle",
        &["harbor ferry", "airport shuttle"],
    ),
    (
        // The control for that row: the same conjunction INSIDE one line coordinates the
        // two bare common-noun phrases into the one phrase they form.
        "the same conjunction inside one line",
        "en",
        "harbor ferry and airport shuttle",
        &["harbor ferry and airport shuttle"],
    ),
    (
        // A language the tagger has no lexicon for is read by the content-run extractor,
        // which reads the runs between the language's own stop words: the line break
        // bounds those runs too.
        "a language read by content runs, written across lines",
        "zh",
        "river stone\nriver stone",
        &["river stone", "river stone"],
    ),
];

#[tokio::test]
async fn no_key_phrase_reaches_across_a_sentence_of_the_document() {
    let comprehend = Comprehend::new();

    for (case, language, text, expected) in ROWS {
        let answer = comprehend
            .ok(
                "DetectKeyPhrases",
                &json!({ "Text": text, "LanguageCode": language }),
            )
            .await;
        let phrases = phrases_of(case, &answer);
        // Each phrase is the document's own characters between its own offsets, in
        // document order and ending on a word of it — checked the one way the phrase
        // boundary suite checks a reported span.
        assert_phrase_spans(case, text, &phrases);
        for (reported, _, _) in &phrases {
            // And it is a phrase of ONE sentence: no phrase carries the break that ended
            // one.
            assert!(
                !reported.contains('\n'),
                "case {case:?}: a key phrase belongs to one sentence, so {reported:?} may \
                 not reach across the line break the document wrote"
            );
        }

        let read: Vec<&str> = phrases
            .iter()
            .map(|(text, _, _)| text.as_str())
            .collect();
        assert_eq!(
            read, *expected,
            "case {case:?}: expected one phrase per phrase the document's sentences hold, \
             got {read:?}"
        );
    }
}

#[tokio::test]
async fn the_batched_operation_bounds_its_phrases_the_same_way() {
    let comprehend = Comprehend::new();

    // One batch per language, since one `LanguageCode` covers every document of a batch.
    for language in ["en", "zh"] {
        let rows: Vec<&Row> = ROWS
            .iter()
            .filter(|(_, code, _, _)| *code == language)
            .collect();
        let answer = comprehend
            .ok(
                "BatchDetectKeyPhrases",
                &json!({
                    "TextList": rows.iter().map(|(_, _, text, _)| *text).collect::<Vec<&str>>(),
                    "LanguageCode": language,
                }),
            )
            .await;
        let results = answer["ResultList"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| panic!("expected a ResultList, got {answer}"));
        assert_eq!(
            results.len(),
            rows.len(),
            "expected one result per document of the {language} batch, got {answer}"
        );
        for ((case, _, _, expected), result) in rows.iter().zip(&results) {
            let read: Vec<String> = phrases_of(case, result)
                .into_iter()
                .map(|(text, _, _)| text)
                .collect();
            assert_eq!(
                read, *expected,
                "case {case:?}: a batched document is analysed as the single-document \
                 operation analyses it, got {read:?}"
            );
        }
    }
}
