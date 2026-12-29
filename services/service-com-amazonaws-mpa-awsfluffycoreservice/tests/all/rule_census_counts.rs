// SPDX-License-Identifier: CC0-1.0

//! The COUNT a handler module's rule census opens with, against the list of rules beneath
//! it.
//!
//! The rule under test: where a hand-written module header of this crate opens a bullet
//! list with a count of the rules its handler enforces beyond the modelled constraints,
//! that count is the number of bullets the list holds. The census is what a maintainer
//! reads before adding or removing a rule on that operation's path, and what a reader
//! diffs against the handler body; a count the list beneath it cannot reach tells that
//! reader some of the refusals the handler decides belong to somebody else.
//!
//! The rows are found on disk — every `.rs` module of `src/` whose header carries the
//! census sentence — rather than listed here, so a handler that adopts the convention
//! later cannot escape the rule, and so a census whose count stops matching its list is a
//! failure of this suite wherever it lives. They differ along what the rule generalises
//! over: the number itself (a single-word count and a two-word one), how the sentence ends
//! (with the bare colon, or with the clause that also fixes the ORDER the rules are decided
//! in), how long each bullet is (one line, or a bullet wrapped over ten continuation
//! lines), and whether prose follows the list or the module's generated contract does.
//!
//! This suite asserts the census, not the refusals: the eleven refusals `CreateApprovalTeam`
//! decides are pinned end-to-end by `write_path_input_validation.rs`, `create_tag_ceiling.rs`,
//! `reserved_tag_namespace.rs`, `idempotent_create_replay.rs`, `approval_team_lifecycle.rs`
//! and `policy_attachment_status.rs`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The sentence a rule census is written with, after its count and the word `rule(s)`.
const CENSUS_SENTENCE: &str = "this handler enforces beyond the modelled constraints";

/// A handler module this service's write path is censused by, asserted to be among the
/// rows so an empty or mis-collected table cannot pass this suite.
const CENSUSED_WRITE_PATH: &str = "ops/create_approval_team.rs";

/// English cardinal number words, the spelling these headers write their counts in (plain
/// English, not a value of this service's model). One through twenty covers every census
/// this convention can carry without a reader having to count past the list itself.
const NUMBER_WORDS: [&str; 20] = [
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
];

/// The number a census count is stated as: an English cardinal, or the digits themselves.
fn stated_count(word: &str) -> Option<usize> {
    let word = word.trim().to_ascii_lowercase();
    if let Some(position) = NUMBER_WORDS.iter().position(|number| *number == word) {
        return Some(position + 1);
    }
    word.parse().ok()
}

/// Every `.rs` module under `src/`, relative to it, so the rows are read off the crate as
/// it stands.
fn source_modules() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut modules = Vec::new();
    let mut pending: Vec<PathBuf> = vec![root.clone()];
    while let Some(directory) = pending.pop() {
        let entries = std::fs::read_dir(&directory)
            .unwrap_or_else(|error| panic!("reading {}: {error}", directory.display()));
        for entry in entries {
            let path = entry
                .unwrap_or_else(|error| panic!("reading {}: {error}", directory.display()))
                .path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let relative = path
                    .strip_prefix(&root)
                    .expect("every module walked is under src/");
                modules.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    modules.sort();
    modules
}

/// One module's rule census: the count its sentence states, and the bullets of the list
/// directly beneath it. `None` when the module carries no census.
///
/// The list runs from the first bullet under the sentence to the first doc line that is
/// neither a bullet nor the continuation of one — the indentation tells them apart, since a
/// continuation is indented past the bullet marker and the prose that follows a list is
/// not.
pub(crate) fn census(source: &str) -> Option<(usize, Vec<String>)> {
    let mut lines = source.lines();
    let mut count = None;
    for line in lines.by_ref() {
        let Some(rest) = line.strip_prefix("//!") else {
            continue;
        };
        let text = rest.trim();
        let Some((before, _)) = text.split_once(CENSUS_SENTENCE) else {
            continue;
        };
        let words: Vec<&str> = before.split_whitespace().collect();
        assert_eq!(
            words.len(),
            2,
            "a rule census reads '<count> rule(s) {CENSUS_SENTENCE}', got {text:?}"
        );
        assert!(
            words[1] == "rule" || words[1] == "rules",
            "a rule census counts RULES, got {text:?}"
        );
        count = Some(
            stated_count(words[0])
                .unwrap_or_else(|| panic!("a census states its count as a number, got {text:?}")),
        );
        break;
    }
    let count = count?;

    let mut bullets: Vec<String> = Vec::new();
    for line in lines {
        let Some(rest) = line.strip_prefix("//!") else {
            break;
        };
        let text = rest.trim();
        if text.is_empty() {
            continue;
        }
        if let Some(bullet) = text.strip_prefix("* ") {
            bullets.push(bullet.to_string());
            continue;
        }
        let indent = rest.len() - rest.trim_start().len();
        if bullets.is_empty() || indent < 3 {
            break;
        }
        // A continuation of the bullet above it.
        if let Some(last) = bullets.last_mut() {
            last.push(' ');
            last.push_str(text);
        }
    }
    Some((count, bullets))
}

#[test]
fn every_rule_census_states_the_number_of_rules_it_lists() {
    let mut rows = 0_usize;
    let mut counts: BTreeSet<usize> = BTreeSet::new();
    let mut censused: BTreeSet<String> = BTreeSet::new();

    for module in source_modules() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(&module);
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
        let Some((stated, bullets)) = census(&source) else {
            continue;
        };
        rows += 1;
        counts.insert(bullets.len());
        censused.insert(module.clone());

        assert_eq!(
            stated,
            bullets.len(),
            "case {module:?}: its header announces {stated} rules and the list beneath it holds \
             {}: {bullets:?}",
            bullets.len()
        );
        for (index, bullet) in bullets.iter().enumerate() {
            assert!(
                bullet.len() > 20,
                "case {module:?}: bullet {index} must state a rule, got {bullet:?}"
            );
        }
    }

    assert!(
        censused.contains(CENSUSED_WRITE_PATH),
        "case {CENSUSED_WRITE_PATH:?}: the censused write path must be among the rows, got \
         {censused:?}"
    );
    assert!(
        rows >= 3,
        "the rows must span every module that carries a census, got {rows} in {censused:?}"
    );
    assert!(
        counts.len() >= 2,
        "the rows must differ in how many rules they census, got {counts:?} over {censused:?}"
    );
}
