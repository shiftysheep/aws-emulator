// SPDX-License-Identifier: CC0-1.0

//! The claims this crate's module headers make about what lies under them.
//!
//! A header paragraph that OPENS with a number and introduces a bulleted list is a CENSUS
//! of that list: the number it states is the number of items listed under it. That census
//! is the one place telling a reader how much of a surface a module covers — which rules a
//! suite claims to own, which values a store derives — so a number that disagrees with its
//! own list leaves a maintainer adding or removing an item with nothing to check against.
//!
//! A header also tells a reader WHICH suites of its file cover a group of rules, and the
//! only durable way to say that is to NAME them: a paragraph that places them instead — by
//! an ordinal, or by where in the file they sit — is falsified as soon as another suite is
//! appended, and a reader who trusts it to find or to extend that group lands on another
//! one. A name stays true wherever the suite moves.
//!
//! Both rules are about every module header of the crate rather than about any one of them,
//! so `every_counted_census_in_a_module_header_counts_its_list` and
//! `no_module_header_places_a_group_of_suites_in_its_file` read them all: `src/`, its
//! `ops/`, `service/` and `state/` modules, and every suite under `tests/all/`.
//! `the_census_reader_spans_the_shapes_a_header_takes` and
//! `the_placement_reader_spans_the_shapes_a_header_takes` hold the two readers themselves to
//! a table of the header shapes those files do not all exhibit, and
//! `every_suite_name_a_suite_header_states_is_a_function_of_that_module` holds the naming
//! the second rule asks for to the functions that exist.
//!
//! The same rule is read over another service's own headers in
//! `services/service-com-amazonaws-mpa-awsfluffycoreservice/tests/all/rule_census_counts.rs`.
//! A crate's test code is not importable from another crate, so the reader is kept here
//! rather than shared; should a test-support crate ever hold one, both belong in it.

use std::fs;
use std::path::{Path, PathBuf};

/// The numbers a census can open with, and the count each one states.
///
/// Spelled `two` through `twelve`, the range the crate's headers use, and the same counts
/// written as digits. `one` is deliberately absent: it reads as an article throughout
/// these headers ("the one request that exposed it"), and a list of a single item is not a
/// census a reader checks a module's coverage against.
const CENSUS_NUMBERS: &[(&str, usize)] = &[
    ("two", 2),
    ("three", 3),
    ("four", 4),
    ("five", 5),
    ("six", 6),
    ("seven", 7),
    ("eight", 8),
    ("nine", 9),
    ("ten", 10),
    ("eleven", 11),
    ("twelve", 12),
];

/// One line of module documentation: its 1-based line number and the text after the
/// `//!` marker, with a single leading space removed so a bullet starts at column 0.
#[derive(Debug)]
struct DocLine {
    number: usize,
    text: String,
}

/// A counted census: the paragraph introducing a bulleted list opens with a number.
#[derive(Debug)]
struct Census {
    /// The 1-based line the counting paragraph starts on.
    line: usize,
    /// That paragraph's first line, so a failure says which census is wrong.
    sentence: String,
    /// The number the paragraph states.
    claimed: usize,
    /// The number of bullets in the list under it.
    listed: usize,
}

/// Whether a documentation line starts a list item.
fn is_bullet(text: &str) -> bool {
    text.starts_with("* ") || text.starts_with("- ")
}

/// Whether a documentation line continues the list item above it (a wrapped line).
fn is_continuation(text: &str) -> bool {
    text.starts_with(' ') && !text.trim().is_empty()
}

/// The runs of module documentation in `source`, each run a block of consecutive `//!`
/// lines. Anything else — code, an item doc comment, a blank line — ends a block, so a
/// paragraph and the list under it belong to one block exactly when nothing separates
/// them in the file.
fn doc_blocks(source: &str) -> Vec<Vec<DocLine>> {
    let mut blocks: Vec<Vec<DocLine>> = Vec::new();
    let mut current: Vec<DocLine> = Vec::new();
    for (index, raw) in source.lines().enumerate() {
        match raw.trim_start().strip_prefix("//!") {
            Some(rest) => current.push(DocLine {
                number: index + 1,
                text: rest.strip_prefix(' ').unwrap_or(rest).to_string(),
            }),
            None => {
                if !current.is_empty() {
                    blocks.push(std::mem::take(&mut current));
                }
            }
        }
    }
    if !current.is_empty() {
        blocks.push(current);
    }
    blocks
}

/// The count the paragraph starting with `first_line` states, or `None` when it opens
/// with anything but a number — a markdown heading, or a sentence like "The rules under
/// test, each asserted over a table…", which counts nothing.
fn claimed_count(first_line: &str) -> Option<usize> {
    let word = first_line
        .split_whitespace()
        .next()?
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_ascii_lowercase();
    CENSUS_NUMBERS
        .iter()
        .find(|(spelled, _)| *spelled == word)
        .map(|(_, count)| *count)
        .or_else(|| {
            // Digits only within the range the spelled words cover, so a paragraph that
            // merely opens with a number of its own (a status, a year) and happens to
            // introduce a list is not read as a census of it.
            word.parse()
                .ok()
                .filter(|count| CENSUS_NUMBERS.iter().any(|(_, listed)| listed == count))
        })
}

/// The index, within `block`, of the first line of the paragraph introducing the list
/// that starts at `list`; `None` when no paragraph does (the list opens the block, or it
/// is nested under another list item).
fn introducing_paragraph(block: &[DocLine], list: usize) -> Option<usize> {
    let mut last = list.checked_sub(1)?;
    while block[last].text.trim().is_empty() {
        last = last.checked_sub(1)?;
    }
    if is_bullet(&block[last].text) || is_continuation(&block[last].text) {
        return None;
    }
    let mut start = last;
    while start > 0 {
        let above = &block[start - 1].text;
        if above.trim().is_empty() || is_bullet(above) || is_continuation(above) {
            break;
        }
        start -= 1;
    }
    Some(start)
}

/// Every counted census in `source`, in the order they appear.
fn censuses(source: &str) -> Vec<Census> {
    let mut found = Vec::new();
    for block in doc_blocks(source) {
        let mut index = 0;
        while index < block.len() {
            if !is_bullet(&block[index].text) {
                index += 1;
                continue;
            }
            let mut end = index;
            while end + 1 < block.len()
                && (is_bullet(&block[end + 1].text) || is_continuation(&block[end + 1].text))
            {
                end += 1;
            }
            let listed = block[index..=end]
                .iter()
                .filter(|line| is_bullet(&line.text))
                .count();
            if let Some(intro) = introducing_paragraph(&block, index) {
                if let Some(claimed) = claimed_count(&block[intro].text) {
                    found.push(Census {
                        line: block[intro].number,
                        sentence: block[intro].text.clone(),
                        claimed,
                        listed,
                    });
                }
            }
            index = end + 1;
        }
    }
    found
}

/// Every `.rs` file under `dir`, at any depth, appended to `out`.
fn rust_files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries =
        fs::read_dir(dir).unwrap_or_else(|error| panic!("reading {}: {error}", dir.display()));
    for entry in entries {
        let path = entry.expect("a readable directory entry").path();
        if path.is_dir() {
            rust_files_under(&path, out);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            out.push(path);
        }
    }
}

/// This crate's own Rust sources: the service's code and its suites, which is where its
/// module headers live.
fn crate_rust_files() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for directory in ["src", "tests"] {
        rust_files_under(&root.join(directory), &mut files);
    }
    files.sort();
    files
}

/// The path a failure names, relative to the crate root.
fn crate_relative(path: &Path) -> String {
    path.strip_prefix(env!("CARGO_MANIFEST_DIR"))
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

/// A census counts the list it introduces, in every module header of this crate.
///
/// The rows are the crate's own headers — `tests/all/rejection_error_classes.rs`,
/// `src/state.rs`, `src/service.rs` and every other module — so a census added, or a rule
/// added to a counted list, is held to this the moment it lands.
#[test]
fn every_counted_census_in_a_module_header_counts_its_list() {
    // The files holding this crate's counted censuses today. A scan that reaches none of
    // them read nothing, and the assertion below would hold vacuously.
    const CENSUS_FILES: &[&str] = &[
        "src/service.rs",
        "src/state.rs",
        "tests/all/rejection_error_classes.rs",
    ];

    let mut reached: Vec<String> = Vec::new();
    for file in crate_rust_files() {
        let source = fs::read_to_string(&file)
            .unwrap_or_else(|error| panic!("reading {}: {error}", file.display()));
        for census in censuses(&source) {
            let case = format!("{}:{}", crate_relative(&file), census.line);
            reached.push(crate_relative(&file));
            assert_eq!(
                census.claimed,
                census.listed,
                "case {case}: the census {:?} states {} item(s), the list under it holds {}",
                census.sentence,
                census.claimed,
                census.listed
            );
        }
    }
    for wanted in CENSUS_FILES {
        assert!(
            reached.iter().any(|read| read == wanted),
            "case {wanted}: expected the scan to read the census this file holds, \
             it read censuses in {reached:?}"
        );
    }
}

/// What the reader above makes of each shape a header takes, over header shapes this
/// crate's own files do not all exhibit: a count that matches, one too low, one too
/// high, both bullet markers, a wrapped counting paragraph, an uncounted introduction, a
/// markdown heading, two censuses in one header, a number outside the counted range,
/// digits, a list no paragraph introduces and a count with no list at all.
#[test]
fn the_census_reader_spans_the_shapes_a_header_takes() {
    struct Case {
        label: &'static str,
        source: &'static [&'static str],
        /// The `(claimed, listed)` pair of each census the reader is to find.
        expected: &'static [(usize, usize)],
    }

    let cases = [
        Case {
            label: "a count that matches its list",
            source: &[
                "//! Three values are DERIVED rather than stored:",
                "//!",
                "//! * one;",
                "//! * another;",
                "//! * a third.",
            ],
            expected: &[(3, 3)],
        },
        Case {
            label: "a count below what the list holds",
            source: &[
                "//! Four rules, each asserted over a table that spans what it generalises over",
                "//! rather than the one request that exposed it:",
                "//!",
                "//! * a;",
                "//! * b;",
                "//! * c;",
                "//! * d;",
                "//! * e;",
                "//! * f;",
                "//! * g;",
                "//! * h.",
            ],
            expected: &[(4, 8)],
        },
        Case {
            label: "a count above what the list holds",
            source: &[
                "//! Five opt-in seams are yours to change:",
                "//!",
                "//! - the first;",
                "//! - the second.",
            ],
            expected: &[(5, 2)],
        },
        Case {
            label: "dash bullets with wrapped lines",
            source: &[
                "//! Two seams are yours to change:",
                "//!",
                "//! - `can_handle` — which requests this service claims. The default matches",
                "//!   the request's resolved route key against the signing name.",
                "//! - `override_refusal` — how this service words a request the framework",
                "//!   refused before any handler ran.",
            ],
            expected: &[(2, 2)],
        },
        Case {
            label: "an introduction that counts nothing",
            source: &[
                "//! The rules under test, each asserted over a table that spans what it",
                "//! generalises over rather than the one request that exposed it:",
                "//!",
                "//! * a;",
                "//! * b;",
                "//! * c.",
            ],
            expected: &[],
        },
        Case {
            label: "a markdown heading over a generated list",
            source: &[
                "//! ## Errors",
                "//!",
                "//! * `ValidationException` (HTTP 400) — 400 response;",
                "//! * `ThrottlingException` (HTTP 429) — 429 response.",
            ],
            expected: &[],
        },
        Case {
            label: "two censuses in one header",
            source: &[
                "//! Three values are DERIVED:",
                "//!",
                "//! * one;",
                "//! * another;",
                "//! * a third.",
                "//!",
                "//! Two rules the stored kinds share:",
                "//!",
                "//! * the first;",
                "//! * the second.",
            ],
            expected: &[(3, 3), (2, 2)],
        },
        Case {
            label: "a number outside the counted range",
            source: &[
                "//! 400 responses carry the clause the body-schema validator states:",
                "//!",
                "//! * one;",
                "//! * another.",
            ],
            expected: &[],
        },
        Case {
            label: "a count written as digits",
            source: &[
                "//! 3 values are DERIVED rather than stored:",
                "//!",
                "//! * one;",
                "//! * another;",
                "//! * a third.",
            ],
            expected: &[(3, 3)],
        },
        Case {
            label: "a list no paragraph introduces",
            source: &["//! * a;", "//! * b."],
            expected: &[],
        },
        Case {
            label: "a count with no list under it",
            source: &[
                "//! TWO operations are the exception, because their own recorded refusals",
                "//! carry another sentence.",
            ],
            expected: &[],
        },
        Case {
            label: "code between the count and the list",
            source: &[
                "//! Two rules, each asserted over a table:",
                "",
                "fn helper() {}",
                "",
                "//! * a;",
                "//! * b.",
            ],
            expected: &[],
        },
        Case {
            label: "an item doc comment is not a module header",
            source: &[
                "/// Three values are DERIVED rather than stored:",
                "///",
                "/// * one;",
                "/// * another.",
            ],
            expected: &[],
        },
    ];

    for case in cases {
        let source = case.source.join("\n");
        let actual: Vec<(usize, usize)> = censuses(&source)
            .iter()
            .map(|census| (census.claimed, census.listed))
            .collect();
        assert_eq!(
            actual,
            case.expected.to_vec(),
            "case {}: expected {:?}, got {actual:?}",
            case.label,
            case.expected
        );
    }
}

/// The nouns a header uses for the things a file's `#[test]` functions are: a claim is only
/// a placement of suites when it is about one of these.
const SUITE_NOUNS: &[&str] = &["suite", "suites", "test", "tests"];

/// The words that place a suite when they stand IN FRONT of the noun — "the last four
/// suites", "the third suite", "the first test" — whether the ordinal counts from either
/// end of the file.
const PLACED_BEFORE: &[&str] = &[
    "first", "last", "final", "closing", "opening", "next", "preceding", "second", "third",
    "fourth", "fifth", "sixth",
];

/// The words that place a suite when they stand just AFTER the noun — "the suite below",
/// "the suites above".
const PLACED_AFTER: &[&str] = &["below", "above"];

/// The phrases that place a suite when they follow the noun as several words — "the suite at
/// the end", "the suites that close the file".
const PLACED_AFTER_PHRASES: &[&str] = &[
    "at the end",
    "that closes the file",
    "that close the file",
    "that opens the file",
    "that open the file",
];

/// How far either side of the noun a placement is read from. A qualifier belongs to the noun
/// phrase it places, so it sits within a few words of the noun: "declare it below, keeping
/// the list sorted" says nothing about where a suite is, even though a suite is named
/// earlier in the sentence.
const PLACEMENT_WINDOW: usize = 3;

/// How far after the noun a multi-word placement is read from, one word more than a single
/// one so "at the end" still counts when an adjective comes first.
const PLACEMENT_PHRASE_WINDOW: usize = 5;

/// A placement claim: a module header locating a suite by where it sits in its file.
#[derive(Debug)]
struct Placement {
    /// The 1-based line the noun sits on.
    line: usize,
    /// The words around it, so a failure says which sentence to rewrite.
    context: String,
    /// The wording that placed it, so a failure says what to replace.
    wording: String,
}

/// The words of a documentation line, lowercased and stripped of the punctuation and markup
/// around them, so `suites:` and `` `below` `` read as `suites` and `below`. An identifier
/// keeps its own underscores, so a suite NAMED in a header is one word and never the noun.
fn words(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|word| {
            word.trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '/')
                .to_ascii_lowercase()
        })
        .filter(|word| !word.is_empty())
        .collect()
}

/// The wording that places the suite noun at `noun`, or `None` when nothing around it does.
fn placing_wording(sequence: &[(usize, String)], noun: usize) -> Option<String> {
    let word_at = |index: usize| sequence[index].1.as_str();
    let start = noun.saturating_sub(PLACEMENT_WINDOW);
    for index in start..noun {
        if PLACED_BEFORE.contains(&word_at(index)) {
            return Some(format!("{} … {}", word_at(index), word_at(noun)));
        }
    }
    let end = (noun + 1 + PLACEMENT_WINDOW).min(sequence.len());
    for index in noun + 1..end {
        if PLACED_AFTER.contains(&word_at(index)) {
            return Some(format!("{} … {}", word_at(noun), word_at(index)));
        }
    }
    let phrase_end = (noun + 1 + PLACEMENT_PHRASE_WINDOW).min(sequence.len());
    let after = sequence[noun + 1..phrase_end]
        .iter()
        .map(|(_, word)| word.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    PLACED_AFTER_PHRASES
        .iter()
        .find(|phrase| after.contains(**phrase))
        .map(|phrase| format!("{} … {phrase}", word_at(noun)))
}

/// Every placement claim in `source`, in the order they appear.
///
/// A claim is read over a whole block of module documentation rather than over one line, so
/// a sentence wrapped across two `//!` lines reads the same as one written on a single line.
fn placements(source: &str) -> Vec<Placement> {
    let mut found = Vec::new();
    for block in doc_blocks(source) {
        let mut sequence: Vec<(usize, String)> = Vec::new();
        for line in &block {
            for word in words(&line.text) {
                sequence.push((line.number, word));
            }
        }
        for noun in 0..sequence.len() {
            if !SUITE_NOUNS.contains(&sequence[noun].1.as_str()) {
                continue;
            }
            if let Some(wording) = placing_wording(&sequence, noun) {
                let from = noun.saturating_sub(PLACEMENT_WINDOW + 1);
                let to = (noun + PLACEMENT_PHRASE_WINDOW + 1).min(sequence.len());
                found.push(Placement {
                    line: sequence[noun].0,
                    context: sequence[from..to]
                        .iter()
                        .map(|(_, word)| word.as_str())
                        .collect::<Vec<_>>()
                        .join(" "),
                    wording,
                });
            }
        }
    }
    found
}

/// No module header of this crate locates a suite by where it sits in its file.
///
/// The rows are the crate's own headers — every module under `src/` and every suite under
/// `tests/all/` — so a header that places a group of suites instead of naming it is held to
/// this the moment it lands.
#[test]
fn no_module_header_places_a_group_of_suites_in_its_file() {
    // Files whose headers talk about this crate's suites. A scan that reads none of them
    // read nothing, and the assertion below would hold vacuously.
    const SUITE_HEADER_FILES: &[&str] = &[
        "tests/all/cluster_endpoint_addressing.rs",
        "tests/all/recovery_control_lifecycle.rs",
        "tests/all/rejection_error_classes/module_header_census.rs",
    ];

    let mut read_with_a_header: Vec<String> = Vec::new();
    let mut placed: Vec<String> = Vec::new();
    for file in crate_rust_files() {
        let source = fs::read_to_string(&file)
            .unwrap_or_else(|error| panic!("reading {}: {error}", file.display()));
        let relative = crate_relative(&file);
        if !doc_blocks(&source).is_empty() {
            read_with_a_header.push(relative.clone());
        }
        for placement in placements(&source) {
            placed.push(format!(
                "{relative}:{} places a suite by where it sits ({:?}) in {:?}",
                placement.line, placement.wording, placement.context
            ));
        }
    }
    assert!(
        placed.is_empty(),
        "case every module header of this crate: expected every group of suites to be NAMED, \
         got {placed:?}"
    );
    for wanted in SUITE_HEADER_FILES {
        assert!(
            read_with_a_header.iter().any(|read| read == wanted),
            "case {wanted}: expected the scan to read this file's header, it read \
             {read_with_a_header:?}"
        );
    }
}

/// What the reader above makes of each shape a header takes, over shapes this crate's own
/// files do not all exhibit: an ordinal in front of the noun counting from either end, a
/// qualifier just after it, a placement wrapped across two lines, both nouns, a suite named
/// rather than placed, a counted group, a qualifier too far from the noun to place it, a
/// placing word about something that is not a suite, and an item doc comment.
#[test]
fn the_placement_reader_spans_the_shapes_a_header_takes() {
    struct Case {
        label: &'static str,
        source: &'static [&'static str],
        /// The number of placements the reader is to find.
        expected: usize,
    }

    let cases = [
        Case {
            label: "an ordinal counting from the end of the file",
            source: &[
                "//! The last four suites are about what FOLLOWS a routing control: the health",
                "//! checks the operation reports.",
            ],
            expected: 1,
        },
        Case {
            label: "an ordinal counting from the start of the file",
            source: &["//! The third suite crosses that order with idempotency."],
            expected: 1,
        },
        Case {
            label: "a qualifier just after the noun",
            source: &["//! The second rule, the one the ORDER suite below states: a cluster"],
            expected: 1,
        },
        Case {
            label: "a placement wrapped across two lines",
            source: &[
                "//! The suite at",
                "//! the end is about the one projection every list operation pages through.",
            ],
            expected: 1,
        },
        Case {
            label: "the other noun for a suite",
            source: &["//! The rule is about every header, so the first test below reads them all."],
            expected: 1,
        },
        Case {
            label: "a group that closes the file",
            source: &["//! The two suites that close the file are both about idempotency."],
            expected: 1,
        },
        Case {
            label: "a suite named rather than placed",
            source: &[
                "//! What FOLLOWS a routing control is covered by",
                "//! `associated_health_checks_are_the_route53_checks_that_follow_the_control`",
                "//! and `the_reported_ids_follow_route53s_own_store`.",
            ],
            expected: 0,
        },
        Case {
            label: "a counted group, which places nothing",
            source: &[
                "//! Two suites here cover the members the endpoint puts on the wire BESIDE the",
                "//! ones the public model declares.",
            ],
            expected: 0,
        },
        Case {
            label: "a qualifier too far from the noun to place it",
            source: &[
                "//! Put a new suite at `tests/all/<name>.rs` and declare it below, keeping the",
                "//! list sorted.",
            ],
            expected: 0,
        },
        Case {
            label: "a noun that is not a suite",
            source: &[
                "//! The tables below span the classes each rule generalises over: every value",
                "//! the model declares plus the omitted case.",
            ],
            expected: 0,
        },
        Case {
            label: "a placing word about the code rather than a suite",
            source: &[
                "//! The one thing about the wiring above that a wire test cannot see: that the",
                "//! router reaches this service at all.",
            ],
            expected: 0,
        },
        Case {
            label: "an item doc comment is not a module header",
            source: &["/// The last four suites are about what FOLLOWS a routing control."],
            expected: 0,
        },
    ];

    for case in cases {
        let source = case.source.join("\n");
        let found = placements(&source);
        assert_eq!(
            found.len(),
            case.expected,
            "case {}: expected {} placement(s), got {found:?}",
            case.label,
            case.expected
        );
    }
}

/// Every suite name a suite header states is a function of the module it documents.
///
/// The naming the placement rule asks for is only durable while the names resolve, so each
/// backticked identifier a header under `tests/` carries — lower snake case, two underscores
/// or more, which is what a suite or a helper of this crate is called — must be defined in
/// the very file whose header states it. Headers under `src/` are left out: they backtick
/// the framework seams and the operation modules a handler lives in, which are not functions
/// of their own file.
#[test]
fn every_suite_name_a_suite_header_states_is_a_function_of_that_module() {
    // The suite headers naming their suites today, so the scan below is not vacuous.
    const NAMING_FILES: &[&str] = &[
        "tests/all/cluster_endpoint_addressing.rs",
        "tests/all/recovery_control_lifecycle.rs",
        "tests/all/rejection_error_classes/module_header_census.rs",
    ];

    let mut reached: Vec<String> = Vec::new();
    for file in crate_rust_files() {
        let relative = crate_relative(&file);
        if !relative.starts_with("tests") {
            continue;
        }
        let source = fs::read_to_string(&file)
            .unwrap_or_else(|error| panic!("reading {}: {error}", file.display()));
        for block in doc_blocks(&source) {
            for line in &block {
                for name in backticked_identifiers(&line.text) {
                    reached.push(relative.clone());
                    let case = format!("{relative}:{}", line.number);
                    assert!(
                        source.contains(&format!("fn {name}(")),
                        "case {case}: the header names `{name}`, which is no function of \
                         this module"
                    );
                }
            }
        }
    }
    for wanted in NAMING_FILES {
        assert!(
            reached.iter().any(|read| read == wanted),
            "case {wanted}: expected the scan to read the suite names this header states, \
             it read names in {reached:?}"
        );
    }
}

/// The backticked identifiers of a documentation line that could name a suite: lower snake
/// case with two underscores or more, which no type, member or path spelled in these headers
/// is.
fn backticked_identifiers(text: &str) -> Vec<String> {
    text.split('`')
        .skip(1)
        .step_by(2)
        .filter(|span| {
            span.matches('_').count() >= 2
                && span.starts_with(|c: char| c.is_ascii_lowercase())
                && span
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        })
        .map(str::to_string)
        .collect()
}
