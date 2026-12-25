// SPDX-License-Identifier: CC0-1.0

//! What `TargetedSentimentMention$Text` and its offsets delimit when the document
//! writes the entity as a NOUN COMPOUND, on the single-document path and through the
//! batch fan-out.
//!
//! The rule asserted here: `Text` is "the text in the document that identifies the
//! entity" and `BeginOffset`/`EndOffset` are the offsets "where the mention begins/ends",
//! so a mention written as a noun phrase is reported over the whole NOMINAL that names
//! the thing — the run of nouns English closes with the phrase's head — rather than over
//! that head alone: `customer service` names a different thing from any other `service` a
//! document could write about. What stands around the nominal describes what is named
//! instead of naming it (the determiner that opens the phrase, an adjective in front of
//! it), so it stays outside the reported span, and the head still says what KIND of thing
//! the compound names, because a compound denotes what its head denotes.
//!
//! The rows span what the rule generalises over: how many nouns the compound holds, what
//! class its head carries, what stands in front of the nominal (a determiner, an
//! adjective, a possessive pronoun), how many compounds one document writes and whether
//! the nominal carries a multi-byte character — the offsets are CHARACTER offsets — with the
//! control row a document whose head carries no noun in front of it at all — which must
//! still be reported over the head alone, so a response that simply widened every mention
//! to its phrase cannot pass either direction of the rule. Every row is read back through
//! `BatchDetectTargetedSentiment` too, because the batch is a fan-out over the same
//! analyser: document `i`'s entities are what the single-document path answers for that
//! text.

use serde_json::{json, Value};

use crate::comprehend_client::Comprehend;

/// The single-document operation.
const SINGLE: &str = "DetectTargetedSentiment";
/// The batched operation, a fan-out over the same analyser.
const BATCH: &str = "BatchDetectTargetedSentiment";
/// The one language targeted sentiment reads.
const LANGUAGE: &str = "en";

/// `(mention Text, BeginOffset, EndOffset, Type)`, as a row writes what it expects.
type Expected = (&'static str, usize, usize, &'static str);

/// `(case, document, every mention the document's nominals must be reported as)`.
type NominalRow = (&'static str, &'static str, &'static [Expected]);

const ROWS: &[NominalRow] = &[
    (
        "a two-noun compound",
        "The customer service was excellent.",
        &[("customer service", 4, 20, "OTHER")],
    ),
    (
        "a compound whose head says what kind of thing it names",
        "The flight crew was rude.",
        &[("flight crew", 4, 15, "PERSON")],
    ),
    (
        "a three-noun compound",
        "The airport shuttle driver was polite.",
        &[("airport shuttle driver", 4, 26, "PERSON")],
    ),
    (
        "an adjective in front of the nominal",
        "The large hotel room was lovely.",
        &[("hotel room", 10, 20, "OTHER")],
    ),
    (
        "a possessive pronoun opening the phrase",
        "Our support team replied quickly.",
        &[("support team", 4, 16, "OTHER")],
    ),
    (
        "two compounds in one document",
        "The delivery driver lost the parcel label.",
        &[
            ("delivery driver", 4, 19, "PERSON"),
            ("parcel label", 29, 41, "OTHER"),
        ],
    ),
    (
        // The offsets are CHARACTER offsets, as AWS documents an entity offset, so a
        // nominal carrying a multi-byte character is reported at 4..14 rather than at
        // the 4..15 its bytes span.
        "a multi-byte character inside the nominal",
        "The café staff were helpful.",
        &[("café staff", 4, 14, "PERSON")],
    ),
    (
        // The control: nothing stands between the determiner and the head, so the
        // nominal IS the head and the reported span may not reach past it.
        "a head with no noun in front of it",
        "The staff were helpful.",
        &[("staff", 4, 9, "PERSON")],
    ),
];

/// The request body of a single-document call.
fn document(text: &str) -> Value {
    json!({ "Text": text, "LanguageCode": LANGUAGE })
}

/// Every mention of one `Entities` array as `(Text, BeginOffset, EndOffset, Type)`, with
/// each mention's `Text` checked against the characters its own offsets delimit.
fn mentions_of(case: &str, text: &str, entities: &Value) -> Vec<(String, usize, usize, String)> {
    let characters: Vec<char> = text.chars().collect();
    let mut read = Vec::new();
    for entity in entities
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an Entities array, got {entities}"))
    {
        for mention in entity["Mentions"].as_array().cloned().unwrap_or_default() {
            let begin = mention["BeginOffset"].as_i64().unwrap_or(-1);
            let end = mention["EndOffset"].as_i64().unwrap_or(-1);
            assert!(
                begin >= 0 && end > begin && end as usize <= characters.len(),
                "case {case:?}: expected 0 <= BeginOffset < EndOffset <= {} characters, \
                 got [{begin}, {end}) in {mention}",
                characters.len()
            );
            let slice: String = characters[begin as usize..end as usize].iter().collect();
            assert_eq!(
                mention["Text"].as_str().unwrap_or_default(),
                slice,
                "case {case:?}: a mention's Text is the document's substring at \
                 [{begin}, {end}), which is {slice:?}"
            );
            read.push((
                slice,
                begin as usize,
                end as usize,
                mention["Type"].as_str().unwrap_or_default().to_string(),
            ));
        }
    }
    read
}

/// Assert that `read` reports every mention of `expected` over the nominal's own
/// characters, and reports no part of one of those nominals as a mention of its own.
fn assert_nominals(case: &str, expected: &[Expected], read: &[(String, usize, usize, String)]) {
    for (wanted, begin, end, entity_type) in expected {
        let found: Vec<&(String, usize, usize, String)> = read
            .iter()
            .filter(|(_, from, to, _)| *from == *begin && *to == *end)
            .collect();
        assert_eq!(
            found.len(),
            1,
            "case {case:?}: expected exactly one mention over [{begin}, {end}), the \
             characters that name {wanted:?}, got {read:?}"
        );
        let (reported, _, _, reported_type) = found[0];
        assert_eq!(
            reported, wanted,
            "case {case:?}: the nominal that identifies the entity is {wanted:?}, got \
             {reported:?} in {read:?}"
        );
        assert_eq!(
            reported_type, entity_type,
            "case {case:?}: a compound denotes what its head denotes, so {wanted:?} is a \
             {entity_type}, got {reported_type:?} in {read:?}"
        );
        // And no word inside that nominal opens a mention of its own: one entity is one
        // group of mentions over the characters that name it.
        let inside: Vec<&(String, usize, usize, String)> = read
            .iter()
            .filter(|(_, from, to, _)| {
                (*from, *to) != (*begin, *end) && *from >= *begin && *to <= *end
            })
            .collect();
        assert!(
            inside.is_empty(),
            "case {case:?}: the characters naming {wanted:?} are one mention, so no part \
             of them is reported as another, got {inside:?} inside [{begin}, {end})"
        );
    }
}

#[tokio::test]
async fn a_mention_covers_the_nominal_that_names_the_entity() {
    let comprehend = Comprehend::new();

    for (case, text, expected) in ROWS {
        let answer = comprehend.ok(SINGLE, &document(text)).await;
        let read = mentions_of(case, text, &answer["Entities"]);
        assert_nominals(case, expected, &read);
    }
}

#[tokio::test]
async fn the_batch_fan_out_reports_the_same_nominals() {
    let comprehend = Comprehend::new();

    let text_list: Vec<&str> = ROWS.iter().map(|(_, text, _)| *text).collect();
    let answer = comprehend
        .ok(
            BATCH,
            &json!({ "TextList": text_list, "LanguageCode": LANGUAGE }),
        )
        .await;
    let results = answer["ResultList"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("expected a ResultList array, got {answer}"));
    assert_eq!(
        results.len(),
        text_list.len(),
        "expected one result per submitted document, got {answer}"
    );
    assert_eq!(
        answer["ErrorList"].as_array().map(Vec::len),
        Some(0),
        "an accepted batch leaves no document unanalysed, got {answer}"
    );

    for (position, (case, text, expected)) in ROWS.iter().enumerate() {
        let result = &results[position];
        assert_eq!(
            result["Index"].as_i64(),
            Some(position as i64),
            "case {case:?}: expected the result at position {position} to carry that \
             Index, got {result}"
        );
        let read = mentions_of(case, text, &result["Entities"]);
        assert_nominals(case, expected, &read);

        // And the whole of document i's answer is what the single-document path returns
        // for that text: the batch is a fan-out over one analyser.
        let single = comprehend.ok(SINGLE, &document(text)).await;
        assert_eq!(
            result["Entities"], single["Entities"],
            "case {case:?}: expected the entities {SINGLE} reports for {text:?}, got \
             {result}"
        );
    }
}
