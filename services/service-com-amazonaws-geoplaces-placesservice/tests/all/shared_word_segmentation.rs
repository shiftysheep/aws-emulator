// SPDX-License-Identifier: CC0-1.0

//! ONE word rule behind both the spans a response reports into the QUERY and the
//! sections it marks in a RESULT's own text.
//!
//! A word is a maximal run of alphanumeric characters — the rule `QueryText` is
//! indexed under, where every other character is a separator — and its place is
//! reported as CHAR indices, which is what `QueryRefinement$StartIndex`/`$EndIndex`
//! and `Highlight$StartIndex`/`$EndIndex` carry. Suggest drives both sides of that
//! rule on one request: a `QueryRefinement` points back into the text the caller
//! sent, while `Highlights` points into the text the response spells. Autocomplete
//! drives the result side on its own.
//!
//! Each test is a TABLE whose rows differ along what the segmentation generalises
//! over: how many words the text holds, which characters separate them (space,
//! comma, period, hyphen, a run of several), whether the words are letters or
//! digits, their casing, and whether characters before a word are multi-byte — the
//! row that separates a CHAR index from a byte offset. The emulator is driven as
//! real HTTP through the same router the front door serves, reusing the harness in
//! [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::places_catalog::{char_span, items, sections, text, Emulator, Section};
use crate::suggest_suggestions::refinements;

/// Suggest's route (`POST /v2/suggest`, this crate's `OPERATIONS.md`).
const SUGGEST: &str = "/v2/suggest";

/// Autocomplete's route (`POST /v2/autocomplete`).
const AUTOCOMPLETE: &str = "/v2/autocomplete";

/// The inclusive maximum of `SuggestRequest$MaxQueryRefinements` (`range 1..10`),
/// asked for so a query of several partial words reports a refinement for each.
const MAX_REFINEMENTS_MAX: i64 = 10;

/// One word of a piece of text with its `[start, end)` CHAR span: the rule the
/// service reports spans under, written here independently of it — a word is a
/// maximal run of alphanumeric characters, which is the rule the free-form query
/// member and a result's text are both read under.
fn words(text: &str) -> Vec<(i64, i64, String)> {
    let characters: Vec<char> = text.chars().collect();
    let mut found: Vec<(i64, i64, String)> = Vec::new();
    let mut open: Option<usize> = None;
    for (index, character) in characters.iter().enumerate() {
        if character.is_alphanumeric() {
            if open.is_none() {
                open = Some(index);
            }
        } else if let Some(start) = open.take() {
            found.push((
                start as i64,
                index as i64,
                characters[start..index].iter().collect(),
            ));
        }
    }
    if let Some(start) = open {
        found.push((
            start as i64,
            characters.len() as i64,
            characters[start..].iter().collect(),
        ));
    }
    found
}

/// Every section the response marks in one piece of ITS OWN text describes whole
/// words of that text: it starts where a word starts, it ends inside or at the end
/// of a word (never in the separators between them), and its value is the span it
/// names, re-sliced out of the reported text.
///
/// A section may cover several words at once — words with nothing but separators
/// between them are marked as one section — so its end is checked against the words
/// it reaches, not against the word it started in.
fn assert_sections_describe_words(case: &str, name: &str, reported: &str, found: &[Section]) {
    let spelled = words(reported);
    for (start, end, value) in found {
        assert!(
            spelled.iter().any(|(word_start, _, _)| word_start == start),
            "case {case}: expected the {name} section [{start}, {end}) to start where a word \
             of {reported:?} starts, got the words {spelled:?}"
        );
        assert!(
            spelled
                .iter()
                .any(|(word_start, word_end, _)| word_start < end && end <= word_end),
            "case {case}: expected the {name} section [{start}, {end}) to end inside a word \
             of {reported:?}, got the words {spelled:?}"
        );
        assert_eq!(
            *value,
            char_span(reported, *start, *end),
            "case {case}: expected the {name} section [{start}, {end}) of {reported:?}, got \
             {value:?}"
        );
    }
}

/// `Highlights` of one result item as `(member name, the text it marks, its
/// sections)`: the title and the address label, the two pieces of a result's own
/// text every item of both operations spells.
fn marked(item: &Value) -> Vec<(&'static str, String, Vec<Section>)> {
    let highlights = item.get("Highlights").cloned().unwrap_or(Value::Null);
    let address = item.get("Place").cloned().unwrap_or_else(|| item.clone());
    let address = address.get("Address").cloned().unwrap_or(Value::Null);
    vec![
        (
            "Title",
            text(item, "Title"),
            sections(highlights.get("Title")),
        ),
        (
            "Address.Label",
            text(&address, "Label"),
            sections(
                highlights
                    .get("Address")
                    .and_then(|address| address.get("Label")),
            ),
        ),
    ]
}

/// Both sides of one Suggest response are read under the same word rule: every
/// `QueryRefinement` span is exactly one word of the query text the caller sent,
/// and every `Highlights` section is whole words of the text the response spells.
///
/// The rows differ along the number of words, the characters separating them,
/// letters versus digits, casing, and whether a multi-byte character sits before a
/// word — the case that tells a CHAR index from a byte offset.
#[tokio::test]
async fn suggest_reports_query_spans_and_result_sections_under_one_word_rule() {
    let emulator = Emulator::new();
    let rows = [
        ("one-partial-word", "Starb"),
        ("two-partial-words", "Spac Nee"),
        ("whole-words", "Space Needle"),
        ("digits", "1600 Pennsylvan"),
        ("upper-cased", "SPACE NEE"),
        ("comma-separated", "Space,Needl"),
        ("period-and-hyphen", "Blue-Bottl.Coff"),
        ("repeated-separators", "Space   ---   Nee"),
        ("leading-and-trailing-separators", " ,Starb, "),
        // An em dash is three bytes, so every char index past it differs from the
        // byte offset of the same character.
        ("multi-byte-before-a-word", "— Starb"),
        ("separators-only", ",,, ---"),
    ];

    let mut refinements_seen = 0;
    let mut sections_seen = 0;
    for (case, query) in rows {
        let body = emulator
            .post_ok(
                case,
                SUGGEST,
                &json!({"QueryText": query, "MaxQueryRefinements": MAX_REFINEMENTS_MAX}),
            )
            .await;

        let typed = words(query);
        for (original, refined, start, end) in refinements(&body) {
            assert!(
                typed.contains(&(start, end, original.clone())),
                "case {case}: expected the refinement of {refined:?} to replace one word of \
                 {query:?}, got {original:?} at [{start}, {end}) against the words {typed:?}"
            );
            refinements_seen += 1;
        }

        for item in items(&body) {
            for (name, reported, found) in marked(&item) {
                assert_sections_describe_words(case, name, &reported, &found);
                sections_seen += found.len();
            }
        }
    }

    assert!(
        refinements_seen > 0 && sections_seen > 0,
        "expected the table to exercise both sides of the rule, got {refinements_seen} \
         refinements and {sections_seen} marked sections"
    );
}

/// The result side of the same rule through the OTHER operation that marks a
/// result's own text: an Autocomplete completion's sections are whole words of the
/// display line it reports, and a word the query spelled in full is marked in full.
#[tokio::test]
async fn autocomplete_marks_whole_words_of_the_text_it_reports() {
    let emulator = Emulator::new();
    let rows = [
        ("partial-word", "Space Need"),
        ("whole-word-mid-text", "Louvre"),
        ("digits", "98109"),
        ("comma-separated", "Space,Needle"),
        ("upper-cased", "SPACE NEEDLE"),
    ];

    let mut sections_seen = 0;
    for (case, query) in rows {
        let body = emulator
            .post_ok(case, AUTOCOMPLETE, &json!({"QueryText": query}))
            .await;
        for item in items(&body) {
            for (name, reported, found) in marked(&item) {
                assert_sections_describe_words(case, name, &reported, &found);
                sections_seen += found.len();
            }
        }
    }
    assert!(
        sections_seen > 0,
        "expected the completions to mark sections of their own text, got none"
    );

    // A query that spells a word of the display line in full marks that whole word,
    // however either side is cased: the query's words and the result's words are
    // normalized the same way before they are compared.
    for (case, query) in [("as-written", "Louvre"), ("re-cased", "lOuVrE")] {
        let body = emulator
            .post_ok(case, AUTOCOMPLETE, &json!({"QueryText": query}))
            .await;
        let item = items(&body)
            .into_iter()
            .find(|item| text(item, "Title").contains("Louvre"))
            .unwrap_or_else(|| panic!("case {case}: expected a completion spelling the query"));
        let title = text(&item, "Title");
        let found = sections(
            item.get("Highlights")
                .and_then(|highlights| highlights.get("Title")),
        );
        let word = words(&title)
            .into_iter()
            .find(|(_, _, word)| word.eq_ignore_ascii_case("Louvre"))
            .unwrap_or_else(|| panic!("case {case}: expected {title:?} to spell the query word"));
        assert!(
            found.contains(&word),
            "case {case}: expected the whole word {word:?} of {title:?} to be marked, got \
             {found:?}"
        );
    }
}
