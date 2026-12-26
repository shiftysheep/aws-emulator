// SPDX-License-Identifier: CC0-1.0

//! Three rules targeted sentiment reports a mention by, on the single-document path and
//! through the `BatchDetectTargetedSentiment` fan-out.
//!
//! 1. An ATTRIBUTE expression is TWO targets. `TargetedSentimentEntityType` names
//!    `ATTRIBUTE` — a property OF something rather than a thing — as a member of its own,
//!    and English writes such a property as a compound whose head names it and whose
//!    nouns in front of it name what HAS it. `TargetedSentimentEntity$Mentions` is "an
//!    array of mentions of the entity in the document", one array per entity, so the
//!    property and its bearer are not one entity: each is reported over its own
//!    characters, in its own `Entities` element. A compound whose head names a THING
//!    stays ONE mention, because there the nouns in front of the head qualify what is
//!    named instead of naming a second thing.
//! 2. A mention covers the WHOLE of what identifies the entity. `Mentions[*].Text` is
//!    "the text in the document that identifies the entity" and `BeginOffset`/`EndOffset`
//!    are "the offset into the document text where the mention begins/ends", so the span
//!    is the mention's own, modifier included where the modifier is part of what names
//!    the thing, and `Text` always equals the document's substring at those offsets.
//! 3. `MentionSentiment` is the sentiment expressed ABOUT the mention. A predicate that
//!    states what its subject FEELS says what that feeling is about rather than what the
//!    document thinks of the subject, so the subject does not carry the predicate's
//!    polarity; a predicate that EVALUATES its subject does.
//!
//! Each table spans what its rule generalises over rather than the one document a
//! divergence was reported on: the class the compound's head and its bearer denote, how
//! many nouns the compound holds, a multi-byte character inside it (the offsets are
//! CHARACTER offsets), both polarities, both numbers of the subject and three forms of
//! `be` — each with the control row the rule must NOT fire on, so a response that split
//! every compound, widened every span or neutralised every subject cannot pass either
//! direction. Every row is read back through the batch too, because the batch is a
//! fan-out over the same analyser: document `i`'s entities are what the single-document
//! path answers for that text.

use serde_json::{json, Value};

use crate::comprehend_client::Comprehend;

/// The single-document operation.
const SINGLE: &str = "DetectTargetedSentiment";
/// The batched operation, a fan-out over the same analyser.
const BATCH: &str = "BatchDetectTargetedSentiment";
/// The one language targeted sentiment reads.
const LANGUAGE: &str = "en";

/// One mention as this suite reads it: `(Text, BeginOffset, EndOffset, Type, Sentiment)`,
/// with the index of the `Entities` element it was reported in.
type Mention = (usize, String, usize, usize, String, String);

/// `(mention Text, BeginOffset, EndOffset, Type)`.
type Span = (&'static str, usize, usize, &'static str);

/// `(case, document, every mention the document's nominals are reported as, in document
/// order, each of which must be its OWN entity group)`.
type NominalRow = (&'static str, &'static str, &'static [Span]);

/// Rule 1. The first five rows write an attribute expression; the last two are the
/// controls — a compound whose head names a thing, and a property noun with nothing in
/// front of it for the document to name as its bearer.
const NOMINALS: &[NominalRow] = &[
    (
        "a property and the thing it is a property of",
        "The product quality was poor.",
        &[
            ("product", 4, 11, "ATTRIBUTE"),
            ("quality", 12, 19, "ATTRIBUTE"),
        ],
    ),
    (
        "a bearer whose own word says what kind of thing it is",
        "The hotel price was outrageous.",
        &[("hotel", 4, 9, "FACILITY"), ("price", 10, 15, "ATTRIBUTE")],
    ),
    (
        "another property noun heading the compound",
        "The laptop battery drains quickly.",
        &[
            ("laptop", 4, 10, "ATTRIBUTE"),
            ("battery", 11, 18, "ATTRIBUTE"),
        ],
    ),
    (
        "a three-noun compound: the bearer is the compound in front of the property",
        "The hotel room price was high.",
        &[
            ("hotel room", 4, 14, "ATTRIBUTE"),
            ("price", 15, 20, "ATTRIBUTE"),
        ],
    ),
    (
        // The offsets are CHARACTER offsets, as AWS documents an entity offset, so the
        // bearer is reported at 4..8 rather than at the 4..9 its bytes span.
        "a multi-byte character in the bearer",
        "The caf\u{e9} price was high.",
        &[
            ("caf\u{e9}", 4, 8, "ATTRIBUTE"),
            ("price", 9, 14, "ATTRIBUTE"),
        ],
    ),
    (
        "the control: a compound whose head names a thing is one mention",
        "The flight crew was rude.",
        &[("flight crew", 4, 15, "PERSON")],
    ),
    (
        "the control: a property noun with no bearer in front of it",
        "The price was reasonable.",
        &[("price", 4, 9, "ATTRIBUTE")],
    ),
];

/// Rule 2. The first two rows write a date whose modifier is part of what names it; the
/// third is the control — a calendar name the document writes with no modifier of its
/// own, whose span may not be widened to the preposition in front of it.
const EXTENTS: &[NominalRow] = &[
    (
        "a date named with the modifier that picks it out",
        "The report is due next Friday.",
        &[("report", 4, 10, "OTHER"), ("next Friday", 18, 29, "DATE")],
    ),
    (
        "another modifier of the same kind",
        "The review is last Tuesday.",
        &[("review", 4, 10, "OTHER"), ("last Tuesday", 14, 26, "DATE")],
    ),
    (
        "the control: a bare calendar name",
        "The meeting is on Friday.",
        &[("meeting", 4, 11, "EVENT"), ("Friday", 18, 24, "DATE")],
    ),
];

/// `(case, document, (mention, the Sentiment it must carry) for each mention)`.
type SentimentRow = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// Rule 3. The first three rows predicate an attitude of their subject; the last two are
/// the controls — a predicate that evaluates its subject, in both polarities.
const SENTIMENTS: &[SentimentRow] = &[
    (
        "a negative attitude, graded, with what it is about behind it",
        "I was very disappointed with the slow delivery.",
        &[("I", "NEUTRAL"), ("delivery", "NEGATIVE")],
    ),
    (
        "a positive attitude of a plural subject",
        "We were delighted with the quiet room.",
        &[("We", "NEUTRAL"), ("room", "POSITIVE")],
    ),
    (
        "a positive attitude, ungraded, after another form of be",
        "I am pleased with the new design.",
        &[("I", "NEUTRAL"), ("design", "POSITIVE")],
    ),
    (
        "the control: a predicate that evaluates its subject, positively",
        "The staff were helpful.",
        &[("staff", "POSITIVE")],
    ),
    (
        "the control: a predicate that evaluates its subject, negatively",
        "The driver was rude.",
        &[("driver", "NEGATIVE")],
    ),
];

/// The request body of a single-document call.
fn document(text: &str) -> Value {
    json!({ "Text": text, "LanguageCode": LANGUAGE })
}

/// Every mention of one `Entities` array, with each mention's `Text` checked against the
/// characters its own offsets delimit — `Text` and the offsets can never disagree.
fn mentions_of(case: &str, text: &str, entities: &Value) -> Vec<Mention> {
    let characters: Vec<char> = text.chars().collect();
    let mut read = Vec::new();
    for (group, entity) in entities
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected an Entities array, got {entities}"))
        .iter()
        .enumerate()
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
                group,
                slice,
                begin as usize,
                end as usize,
                mention["Type"].as_str().unwrap_or_default().to_string(),
                mention["MentionSentiment"]["Sentiment"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            ));
        }
    }
    read
}

/// Assert `read` reports exactly the mentions of `expected`, each in its own `Entities`
/// element and in document order.
fn assert_spans(case: &str, expected: &[Span], read: &[Mention]) {
    let reported: Vec<(&str, usize, usize, &str)> = read
        .iter()
        .map(|(_, text, begin, end, kind, _)| {
            (text.as_str(), *begin, *end, kind.as_str())
        })
        .collect();
    assert_eq!(
        reported, *expected,
        "case {case:?}: expected exactly these mentions, in document order, got {read:?}"
    );
    // One entity is one `Entities` element, so each of these mentions is a group of its
    // own: a property and the thing it is a property of are two targets, not two mentions
    // of one.
    let groups: Vec<usize> = read.iter().map(|(group, ..)| *group).collect();
    let wanted: Vec<usize> = (0..expected.len()).collect();
    assert_eq!(
        groups, wanted,
        "case {case:?}: expected each mention in its own Entities element, got {read:?}"
    );
}

/// Assert every mention named by `expected` carries the `Sentiment` beside it.
fn assert_sentiments(case: &str, expected: &[(&str, &str)], read: &[Mention]) {
    for (wanted, sentiment) in expected {
        let found: Vec<&Mention> = read.iter().filter(|(_, text, ..)| text == wanted).collect();
        assert_eq!(
            found.len(),
            1,
            "case {case:?}: expected exactly one mention of {wanted:?}, got {read:?}"
        );
        assert_eq!(
            found[0].5, *sentiment,
            "case {case:?}: expected {wanted:?} to carry Sentiment {sentiment:?}, got \
             {:?} in {read:?}",
            found[0].5
        );
    }
    assert_eq!(
        read.len(),
        expected.len(),
        "case {case:?}: expected exactly {} mentions, got {read:?}",
        expected.len()
    );
}

#[tokio::test]
async fn an_attribute_expression_is_reported_as_the_property_and_its_bearer() {
    let comprehend = Comprehend::new();

    for (case, text, expected) in NOMINALS {
        let answer = comprehend.ok(SINGLE, &document(text)).await;
        assert_spans(case, expected, &mentions_of(case, text, &answer["Entities"]));
    }
}

#[tokio::test]
async fn a_mention_covers_the_whole_of_what_identifies_the_entity() {
    let comprehend = Comprehend::new();

    for (case, text, expected) in EXTENTS {
        let answer = comprehend.ok(SINGLE, &document(text)).await;
        assert_spans(case, expected, &mentions_of(case, text, &answer["Entities"]));
    }
}

#[tokio::test]
async fn an_attitude_is_reported_about_what_it_is_held_about() {
    let comprehend = Comprehend::new();

    for (case, text, expected) in SENTIMENTS {
        let answer = comprehend.ok(SINGLE, &document(text)).await;
        assert_sentiments(case, expected, &mentions_of(case, text, &answer["Entities"]));
    }
}

#[tokio::test]
async fn the_batch_fan_out_reports_the_same_mentions() {
    let comprehend = Comprehend::new();

    // Every row of all three tables in one batch: the fan-out answers each document with
    // what the single-document path answers for it.
    let cases: Vec<(&str, &str)> = NOMINALS
        .iter()
        .map(|(case, text, _)| (*case, *text))
        .chain(EXTENTS.iter().map(|(case, text, _)| (*case, *text)))
        .chain(SENTIMENTS.iter().map(|(case, text, _)| (*case, *text)))
        .collect();
    let text_list: Vec<&str> = cases.iter().map(|(_, text)| *text).collect();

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

    for (position, (case, text)) in cases.iter().enumerate() {
        let result = &results[position];
        assert_eq!(
            result["Index"].as_i64(),
            Some(position as i64),
            "case {case:?}: expected the result at position {position} to carry that \
             Index, got {result}"
        );
        let single = comprehend.ok(SINGLE, &document(text)).await;
        assert_eq!(
            result["Entities"], single["Entities"],
            "case {case:?}: expected the entities {SINGLE} reports for {text:?}, got \
             {result}"
        );
    }

    // And the batched answer carries each table's rule, read off the batch's own body.
    for (position, (case, text, expected)) in NOMINALS.iter().enumerate() {
        let read = mentions_of(case, text, &results[position]["Entities"]);
        assert_spans(case, expected, &read);
    }
    for (offset, (case, text, expected)) in EXTENTS.iter().enumerate() {
        let position = NOMINALS.len() + offset;
        let read = mentions_of(case, text, &results[position]["Entities"]);
        assert_spans(case, expected, &read);
    }
    for (offset, (case, text, expected)) in SENTIMENTS.iter().enumerate() {
        let position = NOMINALS.len() + EXTENTS.len() + offset;
        let read = mentions_of(case, text, &results[position]["Entities"]);
        assert_sentiments(case, expected, &read);
    }
}
