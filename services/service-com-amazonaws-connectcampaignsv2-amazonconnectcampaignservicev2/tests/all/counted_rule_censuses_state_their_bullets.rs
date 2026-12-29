// SPDX-License-Identifier: CC0-1.0

//! Every module header of this service that COUNTS the rule list printed under it, held to
//! the bullets it prints.
//!
//! The RULE: prose that introduces a bulleted list with a spelled-out count states as many
//! items as the list beneath it holds. A count that disagrees with its own bullets leaves
//! two statements of one rule set in the same comment, and a reader who takes the count at
//! face value reads the trailing bullet as something other than one of the rules the
//! document owns — which is how a rule ends up implemented with an entry in no census at
//! all.
//!
//! [`drift`] is the whole reading: handed a document's source and the fixed text of its
//! counted statement, it answers the first disagreement between that statement and the list
//! directly under it, reading for all four of them — a statement the header does not carry,
//! one introduced by no number word, one followed by no bullet list, and one whose count is
//! not the number of bullets.
//! Nothing is restated from the documents themselves: each row names only the sentence that
//! does the counting, and both the number and the bullets are read off the source the suite
//! was compiled from.
//!
//! The rows span what the rule generalises over: every counted rule census this crate holds
//! — on both sides of the crate (`src/` and `tests/`), written with either bullet marker
//! this crate uses (`*` and `-`), stating counts from two to five, and sitting at the head
//! of its header or deep inside it — plus a table of fabricated documents that each differ
//! from an agreeing one in ONE way.
//!
//! The suite reads source text only: it drives no request, so it owns no harness.

/// The number words a counted statement may count with, so a statement's own number is
/// checked against the bullets under it rather than trusted. `one` is deliberately absent:
/// these documents also use the word as a quantifier ("the one home for it"), and a census
/// of a single item needs no number word to be read.
const NUMBER_WORDS: [(&str, usize); 8] = [
    ("two", 2),
    ("three", 3),
    ("four", 4),
    ("five", 5),
    ("six", 6),
    ("seven", 7),
    ("eight", 8),
    ("nine", 9),
];

/// The markers a bullet of these documents opens with.
const BULLET_MARKERS: [&str; 2] = ["* ", "- "];

/// One counted rule census: the document that holds it, that document's source as the suite
/// was compiled from it, and the fixed text of the sentence that does the counting.
#[derive(Debug, Clone, Copy)]
struct CountedCensus {
    /// The path the assertions name, so a failure says which file to edit.
    document: &'static str,
    /// The source the count and the bullets are both read out of.
    source: &'static str,
    /// The counted statement, minus the number word in front of it — the number is what the
    /// suite reads, so it is never written here.
    phrase: &'static str,
}

/// Every counted rule census this crate holds. The first two are the homes of this
/// service's own clause-wording rules, one on each side of the crate; the rest span the
/// other counted lists, so a count corrected in one home cannot be the only one checked.
fn censuses() -> Vec<CountedCensus> {
    vec![
        CountedCensus {
            document: "src/service/validation.rs",
            source: include_str!("../../src/service/validation.rs"),
            phrase: "things about a clause are this API's own",
        },
        CountedCensus {
            document: "tests/all/validation_refusal_wording.rs",
            source: include_str!("validation_refusal_wording.rs"),
            phrase: "rules, each held over a table of members",
        },
        CountedCensus {
            document: "src/service.rs",
            source: include_str!("../../src/service.rs"),
            phrase: "opt-in seams are yours to change",
        },
        CountedCensus {
            document: "src/service/served_operation.rs",
            source: include_str!("../../src/service/served_operation.rs"),
            phrase: "things about an answer of this service are facts",
        },
        CountedCensus {
            document: "tests/all/campaign_not_found_message.rs",
            source: include_str!("campaign_not_found_message.rs"),
            phrase: "sentences, one per plane",
        },
        CountedCensus {
            document: "tests/all/dial_gate_per_operation_census_has_one_home.rs",
            source: include_str!("dial_gate_per_operation_census_has_one_home.rs"),
            phrase: "readings, each over a table",
        },
        CountedCensus {
            document: "tests/all/date_time_members_take_the_declared_form.rs",
            source: include_str!("date_time_members_take_the_declared_form.rs"),
            phrase: "request-borne shapes that hold a timestamp",
        },
    ]
}

/// The value a number word states, or `None` for a word that counts nothing.
fn stated_count(word: &str) -> Option<usize> {
    NUMBER_WORDS
        .iter()
        .find(|(spelling, _)| *spelling == word)
        .map(|(_, count)| *count)
}

/// The module header of a source file: its contiguous run of `//!` lines, each with the
/// marker and the single space behind it taken off.
///
/// Reachable from the sibling suites: a case elsewhere that holds a module header to what
/// it states reads that header through this one reader rather than a second copy of it
/// (`date_time_members_take_the_declared_form.rs` is one).
pub(crate) fn header_lines(source: &str) -> Vec<String> {
    source
        .lines()
        .skip_while(|line| !line.starts_with("//!"))
        .take_while(|line| line.starts_with("//!"))
        .map(|line| {
            let body = &line["//!".len()..];
            body.strip_prefix(' ').unwrap_or(body).to_string()
        })
        .collect()
}

/// A header split into the blocks an empty doc line separates: a prose paragraph or a
/// bulleted list, each in the order it is printed.
fn blocks(lines: &[String]) -> Vec<Vec<String>> {
    let mut blocks: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            if !current.is_empty() {
                blocks.push(std::mem::take(&mut current));
            }
        } else {
            current.push(line.clone());
        }
    }
    if !current.is_empty() {
        blocks.push(current);
    }
    blocks
}

/// Whether a header line opens a bullet. A continuation line of a bullet is indented, so it
/// is none, and neither is a prose line.
fn opens_a_bullet(line: &str) -> bool {
    BULLET_MARKERS.iter().any(|marker| line.starts_with(marker))
}

/// The first disagreement between a document's counted statement and the list printed under
/// it, of the four this suite reads for. Empty when the count is the number of bullets.
fn drift(source: &str, phrase: &str) -> Vec<String> {
    let lines = header_lines(source);
    if lines.is_empty() {
        return vec!["the file carries no module header at all".to_string()];
    }
    let blocks = blocks(&lines);
    let paragraphs: Vec<String> = blocks.iter().map(|block| block.join(" ")).collect();
    let Some(index) = paragraphs.iter().position(|text| text.contains(phrase)) else {
        return vec![format!(
            "no block of the module header states {phrase:?}"
        )];
    };
    let introduced_by = paragraphs[index]
        .split(phrase)
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .next_back()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let Some(stated) = stated_count(&introduced_by) else {
        return vec![format!(
            "the statement {phrase:?} is introduced by {introduced_by:?}, which counts nothing"
        )];
    };
    let Some(list) = blocks.get(index + 1) else {
        return vec![format!(
            "the counted statement {phrase:?} is followed by no list at all"
        )];
    };
    let opening = list.first().map(String::as_str).unwrap_or_default();
    if !opens_a_bullet(opening) {
        return vec![format!(
            "the block under the counted statement {phrase:?} opens with {opening:?}, which is \
             no bullet"
        )];
    }
    let bulleted = list.iter().filter(|line| opens_a_bullet(line)).count();
    if bulleted != stated {
        return vec![format!(
            "the statement counts {introduced_by:?} ({stated}) and {bulleted} bullets follow it"
        )];
    }
    Vec::new()
}

/// A document written for the negative table: a header whose counted statement is
/// `count_word`, followed by `bullets` bullets written with `marker`.
fn fabricated(count_word: &str, bullets: usize, marker: &str) -> String {
    let mut text = String::from("// SPDX-License-Identifier: CC0-1.0\n\n");
    text.push_str("//! A header written for this suite's negative table.\n//!\n");
    text.push_str(&format!(
        "//! {count_word} rules of its own, all of them held here:\n//!\n"
    ));
    for ordinal in 1..=bullets {
        text.push_str(&format!("//! {marker}the rule numbered {ordinal},\n"));
        text.push_str("//!   stated over two lines like the real ones;\n");
    }
    text.push_str("\nfn placeholder() {}\n");
    text
}

/// The counted statement every fabricated document carries.
const FABRICATED_PHRASE: &str = "rules of its own, all of them held here";

/// Every counted rule census this crate holds states as many rules as it bullets.
#[test]
fn every_counted_census_states_the_bullets_under_it() {
    for census in censuses() {
        let drifted = drift(census.source, census.phrase);
        assert!(
            drifted.is_empty(),
            "case {:?}: expected the counted statement to state the number of bullets under \
             it, got {drifted:?}",
            census.document
        );
    }
}

/// The reading itself: a count that disagrees with its bullets, or a statement that counts
/// no list at all, is answered — so the agreement above is an assertion and not an artefact
/// of a check that passes everything.
#[test]
fn a_count_that_disagrees_with_its_bullets_is_answered() {
    let no_header = "// SPDX-License-Identifier: CC0-1.0\n\nfn placeholder() {}\n".to_string();
    let no_list = concat!(
        "// SPDX-License-Identifier: CC0-1.0\n\n",
        "//! A header written for this suite's negative table.\n//!\n",
        "//! Three rules of its own, all of them held here:\n//!\n",
        "//! they are stated as prose rather than as a list.\n\n",
        "fn placeholder() {}\n",
    )
    .to_string();
    let cases: Vec<(&str, String, &str, usize)> = vec![
        ("an agreeing fabrication", fabricated("Three", 3, "* "), FABRICATED_PHRASE, 0),
        (
            "an agreeing fabrication written with the other marker",
            fabricated("Five", 5, "- "),
            FABRICATED_PHRASE,
            0,
        ),
        ("a count one too low", fabricated("Three", 4, "* "), FABRICATED_PHRASE, 1),
        ("a count one too high", fabricated("Four", 3, "* "), FABRICATED_PHRASE, 1),
        ("a count far too low", fabricated("Two", 9, "- "), FABRICATED_PHRASE, 1),
        (
            "a statement introduced by no number word",
            fabricated("Several", 3, "* "),
            FABRICATED_PHRASE,
            1,
        ),
        ("a counted statement with no list under it", no_list, FABRICATED_PHRASE, 1),
        (
            "a statement the header does not carry",
            fabricated("Three", 3, "* "),
            "rules this document does not state",
            1,
        ),
        ("a file with no module header", no_header, FABRICATED_PHRASE, 1),
    ];
    for (case, source, phrase, expected) in cases {
        let drifted = drift(&source, phrase);
        assert_eq!(
            drifted.len(),
            expected,
            "case {case:?}: expected {expected} disagreement(s), got {drifted:?}"
        );
    }
}
