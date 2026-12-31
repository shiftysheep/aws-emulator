// SPDX-License-Identifier: CC0-1.0

//! The counts this crate's module headers state for the lists under them.
//!
//! A header paragraph that OPENS with a number and introduces a bulleted list is a CENSUS
//! of that list: the number it states is the number of items listed under it. That census
//! is the one place telling a reader how much of a surface a module covers — which rules a
//! suite claims to own, which values a store derives — so a number that disagrees with its
//! own list leaves a maintainer adding or removing an item with nothing to check against.
//!
//! The rule is about every module header of the crate, not about any one of them, so the
//! first test below reads them all: `src/`, its `ops/`, `service/` and `state/` modules,
//! and every suite under `tests/all/`. The second holds the reader itself to a table of
//! the header shapes those files do not all exhibit.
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
