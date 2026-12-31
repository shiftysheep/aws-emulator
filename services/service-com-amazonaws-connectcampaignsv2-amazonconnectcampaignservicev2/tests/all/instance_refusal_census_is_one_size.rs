// SPDX-License-Identifier: CC0-1.0

//! HOW MANY instance-scoped `ResourceNotFoundException` sentences this crate words, and which
//! of them — one size and one membership wherever the crate states them, read back out of the
//! source this suite was compiled from.
//!
//! The rule: a class whose membership is enumerated in ONE doc is counted the same wherever
//! the crate counts it, and a member of that enumeration never introduces itself as standing
//! outside it. A count that disagrees with the list under it, or a member that calls itself a
//! further sentence beside an enumeration that already names it, leaves two statements of one
//! census disagreeing about whether that member is inside or outside the set — and a reader
//! who follows the second looks for an enumeration the first does not contain, which is the
//! drift a census kept in one home exists to prevent.
//!
//! [`drift`] is the whole reading: handed one statement of the census, the item whose doc
//! states it and the membership the enumerating doc prints, it answers the first disagreement
//! between that statement and the census, reading for all three of them — a count that is
//! neither the enumeration's size nor the whole class's, an enumerating doc whose count is not
//! the number of sentences it links, and a member placed outside the enumeration that names
//! it.
//!
//! Nothing of the census is restated here: its membership is the items the enumerating doc
//! links, its size is that list's own length plus the sentence doing the enumerating, and both
//! are held against the crate's other two homes for the same class — the sentences the state
//! module really states (one per enumerated name, all distinct) and the size the suite that
//! drives every one of them over the wire declares for its own census
//! (`instance_refusal_messages.rs`).
//!
//! The rows span what the rule generalises over: every member of the census rather than the
//! docs that happen to count it, each read in its own doc, every paragraph of the state module
//! that states the census at all, plus a table of fabricated statements that each differ from
//! an agreeing one in ONE way (a count one too low, an ordinal past the class, a member placed
//! outside the enumeration, a non-member that legitimately stands outside it, and an
//! enumerating doc whose count is not its list).
//!
//! The suite reads source text and the state module's own sentences: it drives no request, so
//! it owns no harness.

use std::collections::BTreeMap;

use service_com_amazonaws_connectcampaignsv2_amazonconnectcampaignservicev2::state::{
    instance_config_not_found_message, instance_id_not_found_message,
    instance_integration_not_found_message, onboarding_job_not_found_message, IntegrationKind,
    INSTANCE_NOT_FOUND_MESSAGE, INSTANCE_NOT_ONBOARDED_MESSAGE,
};

use super::gate_membership_is_stated_once::{comment_paragraphs, crate_file};

/// The item whose doc enumerates the class, as the crate's docs link it.
const ENUMERATING_ITEM: &str = "INSTANCE_NOT_FOUND_MESSAGE";

/// How the crate names this class in prose, so a paragraph is read as a statement of THIS
/// census rather than of another the crate counts (the campaign refusal sentences are their
/// own class, counted in their own home).
const CLASS_MARKER: &str = "instance-scoped";

/// The number words a statement of the census may count with, cardinal and ordinal, so a
/// statement's own number is checked against the census rather than trusted. `one`/`first` are
/// deliberately absent: these docs also use them as quantifiers ("the one text", "the first
/// of them to answer"), so they count nothing on their own.
const NUMBER_WORDS: [(&str, usize); 16] = [
    ("two", 2),
    ("second", 2),
    ("three", 3),
    ("third", 3),
    ("four", 4),
    ("fourth", 4),
    ("five", 5),
    ("fifth", 5),
    ("six", 6),
    ("sixth", 6),
    ("seven", 7),
    ("seventh", 7),
    ("eight", 8),
    ("eighth", 8),
    ("nine", 9),
    ("ninth", 9),
];

/// How many words behind a number word the class's own noun may sit for that number to be
/// counting the class: enough for the error shape the sentences are carried in to stand between
/// them ("five instance-scoped `ResourceNotFoundException` sentences").
const CLASS_NOUN_WINDOW: usize = 3;

/// The words that place what a doc is about OUTSIDE a set it points at.
const EXCLUSION_PHRASES: [&str; 6] = [
    "beside",
    "outside",
    "apart from",
    "other than",
    "as well as",
    "in addition to",
];

/// How many words in front of the reference to the enumerating item an exclusion word must sit
/// to be relating the doc's own sentence to that enumeration. Elsewhere in a paragraph the same
/// word relates something else entirely (a store beside another, a value outside a grammar), so
/// only that window is read.
const EXCLUSION_WINDOW: usize = 6;

/// The instance every sentence that names one is stated for here: the sentences are read for
/// their identity, not for their wording, which `instance_refusal_messages.rs` pins.
const PROBE_INSTANCE: &str = "census-probe-instance";

/// The value a number word states, or `None` for a word that counts nothing.
fn stated_count(word: &str) -> Option<usize> {
    NUMBER_WORDS
        .iter()
        .find(|(spelling, _)| *spelling == word)
        .map(|(_, count)| *count)
}

/// One word of a doc, as this reading compares it: lowercased, with the punctuation and the
/// link and code markers these docs wrap a word in taken off either end.
fn normalised(word: &str) -> String {
    word.trim_matches(|character: char| {
        !character.is_alphanumeric() && character != '-' && character != '_'
    })
    .to_ascii_lowercase()
}

/// Whether a word is the class's own noun — the class as the crate names it, or the thing it
/// is a class OF.
fn names_the_class(word: &str) -> bool {
    word == CLASS_MARKER || word.starts_with("sentence")
}

/// Every item a doc paragraph links, in the order it links them: the ``[`name`]`` form this
/// crate's docs point at a sibling item with, each item named once.
fn doc_links(paragraph: &str) -> Vec<String> {
    let mut links: Vec<String> = Vec::new();
    let mut rest = paragraph;
    while let Some(open) = rest.find("[`") {
        let after = &rest[open + "[`".len()..];
        let Some(close) = after.find("`]") else {
            break;
        };
        let path = &after[..close];
        // A link may spell a path (`crate::state::x`); the item it names is its last segment.
        let item = path.rsplit("::").next().unwrap_or(path).to_string();
        if !links.contains(&item) {
            links.push(item);
        }
        rest = &after[close + "`]".len()..];
    }
    links
}

/// Every count a paragraph states ABOUT this class: a number word whose next few words name the
/// class, as the word it was written with and the number it names. A number word that counts
/// something else of a sentence (the operations that state it, the halves of a gate) has no
/// class noun behind it and is none of these.
fn counted_sentences(paragraph: &str) -> Vec<(String, usize)> {
    let words: Vec<String> = paragraph.split_whitespace().map(normalised).collect();
    let mut counts: Vec<(String, usize)> = Vec::new();
    for (at, word) in words.iter().enumerate() {
        let Some(count) = stated_count(word) else {
            continue;
        };
        let from = (at + 1).min(words.len());
        let to = (at + 1 + CLASS_NOUN_WINDOW).min(words.len());
        if words[from..to].iter().any(|behind| names_the_class(behind)) {
            counts.push((word.clone(), count));
        }
    }
    counts
}

/// Whether a paragraph places the sentence it is the doc of OUTSIDE the enumeration: an
/// exclusion word in the [`EXCLUSION_WINDOW`] words directly in front of its reference to the
/// enumerating item.
fn placed_outside_the_enumeration(paragraph: &str) -> bool {
    let reference = ENUMERATING_ITEM.to_ascii_lowercase();
    let words: Vec<String> = paragraph.split_whitespace().map(normalised).collect();
    words
        .iter()
        .enumerate()
        .filter(|(_, word)| **word == reference)
        .any(|(at, _)| {
            let window = words[at.saturating_sub(EXCLUSION_WINDOW)..at].join(" ");
            EXCLUSION_PHRASES
                .iter()
                .any(|phrase| window.contains(phrase))
        })
}

/// Whether a paragraph states this census: it names the class the way the crate names it, and
/// either counts the class or points at the doc that enumerates it. A paragraph that merely
/// mentions a sentence of the class states nothing about its size or its membership.
fn states_the_census(paragraph: &str) -> bool {
    paragraph.contains(CLASS_MARKER)
        && (!counted_sentences(paragraph).is_empty()
            || doc_links(paragraph)
                .iter()
                .any(|item| item == ENUMERATING_ITEM))
}

/// Whether a line of source declares `item` — the one line of a module that owns its doc.
fn declares(line: &str, item: &str) -> bool {
    line.starts_with(&format!("pub fn {item}("))
        || line.starts_with(&format!("pub const {item}:"))
}

/// The doc of one item of a source file, as the paragraphs an empty doc line separates: the
/// contiguous run of `///` lines directly above its declaration.
fn item_doc_paragraphs(source: &str, item: &str) -> Vec<String> {
    let lines: Vec<&str> = source.lines().collect();
    let declaration = lines
        .iter()
        .position(|line| declares(line, item))
        .unwrap_or_else(|| panic!("expected src/state.rs to declare {item}"));
    let start = lines[..declaration]
        .iter()
        .rposition(|line| !line.trim_start().starts_with("///"))
        .map_or(0, |at| at + 1);
    comment_paragraphs(&lines[start..declaration].join("\n"))
}

/// The enumeration of the class: the paragraph of [`ENUMERATING_ITEM`]'s doc that counts it,
/// and the sentences it links.
#[derive(Debug, Clone)]
struct Enumeration {
    /// The paragraph itself, so an assertion can print the statement it failed on.
    paragraph: String,
    /// The sentences it links, each named once — the membership every other statement of the
    /// census is read against.
    members: Vec<String>,
}

/// The enumeration read off the state module's source.
fn enumeration(source: &str) -> Enumeration {
    let counting: Vec<String> = item_doc_paragraphs(source, ENUMERATING_ITEM)
        .into_iter()
        .filter(|paragraph| {
            paragraph.contains(CLASS_MARKER) && !counted_sentences(paragraph).is_empty()
        })
        .collect();
    match counting.as_slice() {
        [paragraph] => Enumeration {
            paragraph: paragraph.clone(),
            members: doc_links(paragraph)
                .into_iter()
                .filter(|item| item != ENUMERATING_ITEM)
                .collect(),
        },
        other => panic!(
            "case {ENUMERATING_ITEM:?}: expected its doc to count the class in exactly one \
             paragraph, the one home of the membership, got {other:?}"
        ),
    }
}

/// Every member of the census: the sentence that enumerates the others, and those others.
fn census_members(enumeration: &Enumeration) -> Vec<String> {
    let mut members = vec![ENUMERATING_ITEM.to_string()];
    members.extend(enumeration.members.iter().cloned());
    members
}

/// Every disagreement between one statement of the census and the census itself, of the three
/// this suite reads for. Empty when the statement agrees with it.
fn drift(paragraph: &str, item: &str, enumerated: &[String]) -> Vec<String> {
    let mut drifted: Vec<String> = Vec::new();
    if item == ENUMERATING_ITEM {
        // The enumerating doc counts the list it prints: its own links ARE the membership, so
        // a count that is not their number is the first disagreement of the two homes.
        let linked = doc_links(paragraph)
            .into_iter()
            .filter(|name| name != ENUMERATING_ITEM)
            .count();
        for (word, count) in counted_sentences(paragraph) {
            if count != linked {
                drifted.push(format!(
                    "the enumeration counts {word:?} ({count}) and links {linked} sentences"
                ));
            }
        }
        return drifted;
    }
    let whole = enumerated.len() + 1;
    for (word, count) in counted_sentences(paragraph) {
        if count != enumerated.len() && count != whole {
            drifted.push(format!(
                "it counts the class {word:?} ({count}) where the enumeration names \
                 {} sentences and the class holds {whole} in all",
                enumerated.len()
            ));
        }
    }
    if placed_outside_the_enumeration(paragraph) && enumerated.iter().any(|name| name == item) {
        drifted.push(format!(
            "it places {item} outside an enumeration that names it"
        ));
    }
    drifted
}

/// The sentence one member of the census states, so a name the enumeration links is held to a
/// text the crate really words and two members cannot be one text under two names. A name this
/// table does not hold is a membership the state module and the enumeration disagree about.
fn sentence_of(item: &str, instance: &str) -> String {
    match item {
        "INSTANCE_NOT_FOUND_MESSAGE" => INSTANCE_NOT_FOUND_MESSAGE.to_string(),
        "INSTANCE_NOT_ONBOARDED_MESSAGE" => INSTANCE_NOT_ONBOARDED_MESSAGE.to_string(),
        "instance_config_not_found_message" => instance_config_not_found_message(instance),
        "instance_id_not_found_message" => instance_id_not_found_message(instance),
        "onboarding_job_not_found_message" => onboarding_job_not_found_message(instance),
        "instance_integration_not_found_message" => {
            instance_integration_not_found_message(instance, IntegrationKind::Lambda)
        }
        other => panic!(
            "case {other:?}: the enumeration links a sentence this suite cannot state — a \
             member added to the class is stated here too, or the enumeration names an item \
             that is none of it"
        ),
    }
}

/// The size the crate's wire-side census of these sentences declares, read off that suite's own
/// source (`const ALL_REFUSALS: [Refusal; N]`) rather than restated here.
fn declared_census_size() -> usize {
    let source = crate_file("tests/all/instance_refusal_messages.rs");
    let marker = "const ALL_REFUSALS: [Refusal; ";
    let at = source.find(marker).unwrap_or_else(|| {
        panic!("expected tests/all/instance_refusal_messages.rs to declare {marker:?}")
    }) + marker.len();
    let digits: String = source[at..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().unwrap_or_else(|err| {
        panic!("expected a census size behind {marker:?}, got {digits:?}: {err}")
    })
}

/// Every statement this crate makes about the size and the membership of its instance-scoped
/// 404 class agrees with the one enumeration of it — and the class has no further home.
#[test]
fn every_statement_of_the_census_states_one_size_and_membership() {
    let source = crate_file("src/state.rs");
    let enumeration = enumeration(&source);
    let members = census_members(&enumeration);
    assert_eq!(
        members.len(),
        declared_census_size(),
        "case \"the class's size\": expected the enumeration plus the sentence that enumerates \
         it to be the census the crate drives over the wire, got {members:?}"
    );

    let mut statements: Vec<String> = Vec::new();
    for item in &members {
        for paragraph in item_doc_paragraphs(&source, item) {
            if !states_the_census(&paragraph) {
                continue;
            }
            let drifted = drift(&paragraph, item, &enumeration.members);
            assert!(
                drifted.is_empty(),
                "case {item:?}: expected its statement of the class to agree with the one \
                 enumeration of it ({:?}), got {drifted:?} in {paragraph:?}",
                enumeration.paragraph
            );
            statements.push(paragraph);
        }
    }
    assert!(
        statements.len() >= 2,
        "case \"the statements read\": expected the enumeration and at least one member's \
         placement in it to be read, got {statements:?}"
    );

    // No third home: a paragraph of the state module that states this census is the doc of a
    // member of it, so the size and the membership are not stated anywhere a member's reader
    // would not find them.
    let docs: Vec<String> = members
        .iter()
        .flat_map(|item| item_doc_paragraphs(&source, item))
        .collect();
    for paragraph in comment_paragraphs(&source)
        .into_iter()
        .filter(|paragraph| states_the_census(paragraph))
    {
        assert!(
            docs.contains(&paragraph),
            "case \"src/state.rs\": expected every statement of this class to sit in the doc of \
             a member of it, got {paragraph:?}"
        );
    }
}

/// The membership the enumeration prints is the state module's: every name it links is a
/// sentence the crate states, and no two of them are one text.
#[test]
fn every_enumerated_name_is_a_sentence_of_its_own() {
    let source = crate_file("src/state.rs");
    let members = census_members(&enumeration(&source));
    let mut sentences: BTreeMap<String, String> = BTreeMap::new();
    for item in &members {
        let sentence = sentence_of(item, PROBE_INSTANCE);
        assert!(
            !sentence.trim().is_empty(),
            "case {item:?}: expected the class's member to state a sentence, got {sentence:?}"
        );
        if let Some(previous) = sentences.insert(sentence.clone(), item.clone()) {
            panic!(
                "case {item:?}: expected each member of the class to be a sentence of its own, \
                 got the text {previous:?} states: {sentence:?}"
            );
        }
    }
    assert_eq!(
        sentences.len(),
        members.len(),
        "case \"the class's sentences\": expected one distinct sentence per member {members:?}, \
         got {sentences:?}"
    );
}

/// The reading itself, over fabricated statements that each differ from an agreeing one in ONE
/// way — so the agreement above is an assertion and not an artefact of a reading that answers
/// everything clean.
#[test]
fn a_statement_that_disagrees_with_the_census_is_answered() {
    let enumerated: Vec<String> = [
        "instance_config_not_found_message",
        "instance_id_not_found_message",
        "onboarding_job_not_found_message",
        "INSTANCE_NOT_ONBOARDED_MESSAGE",
        "instance_integration_not_found_message",
    ]
    .iter()
    .map(|name| name.to_string())
    .collect();
    let member = "instance_integration_not_found_message";
    let links = enumerated
        .iter()
        .map(|name| format!("[`{name}`]"))
        .collect::<Vec<String>>()
        .join(", ");

    let cases: Vec<(&str, String, &str, usize)> = vec![
        (
            "a member stating itself one of the enumeration",
            "The one text this plane states about a record it does not hold — one of the five \
             instance-scoped `ResourceNotFoundException` sentences [`INSTANCE_NOT_FOUND_MESSAGE`] \
             enumerates, and the only one of the six sentences this class holds that reports on \
             a record of that plane."
                .to_string(),
            member,
            0,
        ),
        (
            "a member placed outside the enumeration that names it",
            "The one text this plane states about a record it does not hold — the sixth \
             instance-scoped `ResourceNotFoundException` sentence beside the five \
             [`INSTANCE_NOT_FOUND_MESSAGE`] enumerates."
                .to_string(),
            member,
            1,
        ),
        (
            "a member counting the class past its size",
            "One of the seven instance-scoped sentences [`INSTANCE_NOT_FOUND_MESSAGE`] \
             enumerates."
                .to_string(),
            member,
            1,
        ),
        (
            "a member counting the enumeration one too low",
            "One of the four instance-scoped sentences [`INSTANCE_NOT_FOUND_MESSAGE`] \
             enumerates."
                .to_string(),
            member,
            1,
        ),
        (
            "a sentence of another class standing outside this one",
            "The campaign plane's own sentence, stated beside the five instance-scoped \
             sentences [`INSTANCE_NOT_FOUND_MESSAGE`] enumerates."
                .to_string(),
            "campaign_absent_message",
            0,
        ),
        (
            "an exclusion word relating something other than the enumeration",
            "The one text this plane states about a record it does not hold, stored beside the \
             instance's own record — one of the five instance-scoped sentences \
             [`INSTANCE_NOT_FOUND_MESSAGE`] enumerates."
                .to_string(),
            member,
            0,
        ),
        (
            "an enumeration that counts the list it prints",
            format!(
                "Each of the other five instance-scoped sentences is stated by its own \
                 operations: {links}."
            ),
            ENUMERATING_ITEM,
            0,
        ),
        (
            "an enumeration counting one more than it links",
            format!(
                "Each of the other six instance-scoped sentences is stated by its own \
                 operations: {links}."
            ),
            ENUMERATING_ITEM,
            1,
        ),
    ];

    for (case, paragraph, item, expected) in cases {
        let drifted = drift(&paragraph, item, &enumerated);
        assert_eq!(
            drifted.len(),
            expected,
            "case {case:?}: expected {expected} disagreement(s) with the census, got {drifted:?}"
        );
    }

    // What the reading takes for a statement of THIS census: the class named as the crate names
    // it, and a count of it or the enumeration pointed at. Another class's count is none of it.
    let cases: Vec<(&str, &str, bool)> = vec![
        (
            "a count of this class",
            "Each of the other five instance-scoped sentences is stated by its own operations.",
            true,
        ),
        (
            "a placement in this class",
            "One of the sentences [`INSTANCE_NOT_FOUND_MESSAGE`] enumerates, instance-scoped \
             like the rest.",
            true,
        ),
        (
            "another class counted in its own home",
            "This service words that one refusal in three sentences, and which of them an \
             operation answers is a fact of its own wire.",
            false,
        ),
        (
            "a mention of a sentence of this class that counts nothing",
            "The removal of an instance's configuration states its own instance-scoped \
             sentence instead.",
            false,
        ),
    ];
    for (case, paragraph, expected) in cases {
        assert_eq!(
            states_the_census(paragraph),
            expected,
            "case {case:?}: expected states_the_census to answer {expected}, got {:?}",
            states_the_census(paragraph)
        );
    }
}
