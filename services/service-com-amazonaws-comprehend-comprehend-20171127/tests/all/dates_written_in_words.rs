// SPDX-License-Identifier: CC0-1.0

//! RULE: a date expression names a calendar day whether its day part is written in
//! digits or spelled out as an English ordinal word — the ordinal word being read as
//! the day where `of` or the determiner `the` links it to the calendar word it names a
//! day of, the link English needs to keep it apart from the adverbial ordinal (`may
//! first be reviewed`) — and such an expression is reported as ONE `DATE` entity whose
//! span covers the whole mention, the determiner and the linking word included.
//!
//! `DATE` is the modelled `EntityType` member for a mention naming a full date, a day,
//! a month or a year
//! (`smithy_query(query="shape",shape="EntityType",model_path="services/service-com-amazonaws-comprehend-comprehend-20171127/smithy-model/com-amazonaws-comprehend-comprehend-20171127.json")`),
//! and `Entity$BeginOffset`/`Entity$EndOffset` are "the zero-based offset from the
//! beginning of the source text to the first/last character in the entity", so the
//! offsets have to delimit exactly the mention's own characters.
//!
//! The rows of each table differ along what the rule generalises over — how the day is
//! written (digits, a digit with its ordinal suffix, an ordinal word, a compound
//! ordinal word), what joins it to the calendar word (nothing, `of`, `the`), the order
//! of the two parts, which calendar word carries the day (a month name, an abbreviated
//! month name, a weekday), whether a year follows and whether a modifier places the
//! expression — rather than along the particular day or month named.

use serde_json::{json, Value};

use crate::comprehend_client::Comprehend;
// The two readings every entity suite of this crate shares: the `Entities` array of an
// answer, and the CHARACTER offsets the modelled members require for a span of a
// document. They live beside the first suite that needed them.
use crate::detect_pii_entities::{entities, expected_offsets};

/// The entities `text` is answered with, analysed as English.
async fn detected(comprehend: &Comprehend, case: &str, text: &str) -> Vec<Value> {
    let output = comprehend
        .ok(
            "DetectEntities",
            &json!({ "Text": text, "LanguageCode": "en" }),
        )
        .await;
    entities(case, &output)
}

/// Assert that `document` is answered with exactly one `DATE` entity and that it
/// delimits `mention`: the Text it reports, the characters its offsets cut out of the
/// document, and the offsets of `mention` in the document all have to agree.
fn assert_one_date_mention(case: &str, document: &str, mention: &str, found: &[Value]) {
    let dates: Vec<&Value> = found
        .iter()
        .filter(|entity| entity["Type"].as_str() == Some("DATE"))
        .collect();
    assert_eq!(
        dates.len(),
        1,
        "case {case:?}: expected exactly one DATE entity in {document:?}, got {found:?}"
    );
    let date = dates[0];

    let (begin, end) = expected_offsets(case, document, mention);

    assert_eq!(
        date["Text"].as_str(),
        Some(mention),
        "case {case:?}: expected the whole mention {mention:?}, got {date}"
    );
    assert_eq!(
        date["BeginOffset"].as_i64(),
        Some(begin),
        "case {case:?}: expected BeginOffset {begin}, the mention's first character, got {date}"
    );
    assert_eq!(
        date["EndOffset"].as_i64(),
        Some(end),
        "case {case:?}: expected EndOffset {end}, one past the mention's last character, got \
         {date}"
    );

    let score = date["Score"].as_f64().unwrap_or(f64::NAN);
    assert!(
        score > 0.0 && score <= 1.0,
        "case {case:?}: expected a Score in (0, 1], got {score} in {date}"
    );
}

/// `(case, document, the mention the recogniser must report as one DATE)`.
const DAY_AND_MONTH: &[(&str, &str, &str)] = &[
    (
        "an ordinal word joined to the month by \"of\", in lowercase prose",
        "the parcel arrives on the sixth of august",
        "the sixth of august",
    ),
    (
        "an ordinal word joined to a capitalized month by \"of\"",
        "The hearing is set for the first of May at the courthouse.",
        "the first of May",
    ),
    (
        "a compound ordinal word written with a hyphen",
        "We close the books on the twenty-first of March.",
        "the twenty-first of March",
    ),
    (
        "a compound ordinal word written with a space",
        "Delivery lands the twenty first of June.",
        "the twenty first of June",
    ),
    (
        "an ordinal word with the year behind the month",
        "The lease started the ninth of April 2024 in Seattle.",
        "the ninth of April 2024",
    ),
    (
        "an ordinal word with an abbreviated month name",
        "The filing is due the sixth of Sept.",
        "the sixth of Sept",
    ),
    (
        "an ordinal word behind the month and its determiner",
        "The audit begins August the sixth.",
        "August the sixth",
    ),
    (
        "a digit day joined to the month by \"of\"",
        "The parcel arrives on the 6th of August.",
        "the 6th of August",
    ),
    (
        // The determiner stands inside the mention wherever the day is written in
        // front of the month, which is the span the recorded expectation reads for
        // the word form ("the sixth of august"); the digit form of the same
        // construction is reported the same way rather than on a second convention.
        "a digit day with its determiner and no \"of\"",
        "The parcel arrives on the 6 August shipment.",
        "the 6 August",
    ),
    (
        "a digit day behind the month and its determiner",
        "The audit begins August the 6th.",
        "August the 6th",
    ),
    (
        "a digit day in front of the month, which carries neither",
        "The parcel arrives on 6 August.",
        "6 August",
    ),
    (
        "a digit day behind the month, which carries neither",
        "The parcel arrives on August 6.",
        "August 6",
    ),
    (
        "an ordinal word naming the day of the weekday it narrows",
        "The release ships Friday the thirteenth.",
        "Friday the thirteenth",
    ),
    (
        "a digit day naming the day of the weekday it narrows",
        "The release ships Friday the 13th.",
        "Friday the 13th",
    ),
    (
        "a modifier placing a month that carries an ordinal word",
        "The rates change next January the fifth for everyone.",
        "next January the fifth",
    ),
    (
        "multi-byte characters in front of the mention",
        "Caf\u{e9} notes \u{2014} the review is the sixth of august.",
        "the sixth of august",
    ),
];

#[tokio::test]
async fn a_day_written_in_words_names_a_date_as_one_whole_mention() {
    let comprehend = Comprehend::new();

    for (case, document, mention) in DAY_AND_MONTH {
        let found = detected(&comprehend, case, document).await;
        assert_one_date_mention(case, document, mention, &found);
    }
}

/// Every English ordinal word a day of a month is written with: the ordinals of 1 to
/// 31, the days a Gregorian month can name — the catalog the handler's day-part
/// pattern is built from, listed here so the rule is asserted over all of it and not
/// only over the one day the recorded line named.
const ORDINAL_DAYS: &[&str] = &[
    "first",
    "second",
    "third",
    "fourth",
    "fifth",
    "sixth",
    "seventh",
    "eighth",
    "ninth",
    "tenth",
    "eleventh",
    "twelfth",
    "thirteenth",
    "fourteenth",
    "fifteenth",
    "sixteenth",
    "seventeenth",
    "eighteenth",
    "nineteenth",
    "twentieth",
    "twenty-first",
    "twenty-second",
    "twenty-third",
    "twenty-fourth",
    "twenty-fifth",
    "twenty-sixth",
    "twenty-seventh",
    "twenty-eighth",
    "twenty-ninth",
    "thirtieth",
    "thirty-first",
];

/// The rule holds for every day of the month, not for the one the recording wrote:
/// each ordinal word, in each of the two orders English writes the day and the month
/// in, is one DATE covering the whole mention.
#[tokio::test]
async fn every_ordinal_day_of_the_month_is_a_date() {
    let comprehend = Comprehend::new();

    for ordinal in ORDINAL_DAYS {
        for (order, mention) in [
            ("the day in front of the month", format!("the {ordinal} of October")),
            ("the day behind the month", format!("October the {ordinal}")),
        ] {
            let case = format!("{ordinal:?}, {order}");
            let document = format!("The shipment clears customs on {mention} at the depot.");
            let found = detected(&comprehend, &case, &document).await;
            assert_one_date_mention(&case, &document, &mention, &found);
        }
    }
}

/// The day part is read as a day only where a calendar word stands beside it: an
/// ordinal word on its own, or in front of something that is not a month, names no
/// date, so the rule cannot be satisfied by typing every ordinal word DATE.
#[tokio::test]
async fn an_ordinal_word_without_a_calendar_word_names_no_date() {
    let comprehend = Comprehend::new();

    for (case, document) in [
        (
            "an ordinal word in front of a noun that is no month",
            "the first of many reviewers signed off on the draft",
        ),
        (
            "an ordinal word ranking a step",
            "the second step of the process is the slowest",
        ),
        (
            "an ordinal word behind a word that names no calendar unit",
            "the chapter the twentieth revision changed is short",
        ),
        (
            // Three month names are ordinary English words as well, so an ordinal
            // word standing behind one with nothing linking them is the adverbial
            // ordinal of that verb, not the day of a month.
            "an adverbial ordinal behind a month name that is also a verb",
            "the panel may first review the draft before it rules",
        ),
        (
            "an adverbial ordinal behind another month name that is also a verb",
            "the protesters march second in the order of the parade",
        ),
    ] {
        let found = detected(&comprehend, case, document).await;
        let dates: Vec<&Value> = found
            .iter()
            .filter(|entity| entity["Type"].as_str() == Some("DATE"))
            .collect();
        assert!(
            dates.is_empty(),
            "case {case:?}: expected no DATE entity in {document:?}, got {dates:?}"
        );
    }
}
