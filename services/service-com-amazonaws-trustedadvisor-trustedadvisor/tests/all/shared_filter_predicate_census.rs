// SPDX-License-Identifier: CC0-1.0

//! Every shared selection predicate of this crate held to the census printed
//! above it: the reads that SELECT with a predicate are enumerated where that
//! predicate is stated, and nowhere else keeps a list of its own.
//!
//! The RULE: a selection rule several reads share is stated once, where it is
//! decided, and the one document above it enumerates exactly the operations
//! whose handlers build and apply it — no reader left out, and none named that
//! does not. Two lists of one set drift apart one edit at a time, and a census
//! is read as EXHAUSTIVE: a maintainer who trusts it concludes the reads it
//! names are the only ones a change to the predicate reaches, and carries that
//! change — or an "exhaustive" suite of tests — past the operation the list
//! forgot.
//!
//! Both halves are read off the source this suite was compiled from, and the
//! readers are DISCOVERED rather than listed here: a handler that selects with a
//! predicate is one whose own source builds it, so adding a fourth reader to a
//! predicate fails the census that still names three.
//!
//! The rows span what the rule generalises over: a predicate reached by two
//! reads and by three, one every reader builds directly and one reads reach
//! through another predicate, and a census that is a whole filter set as well as
//! one that is a single member.
//!
//! The suite reads source text only: it drives no request, so it owns no
//! harness. What the predicates DO is driven over the wire by
//! `tests/all/list_filter_predicates.rs` (the per-resource read against the
//! sibling reads it shares both predicates with),
//! `tests/all/shared_classification_filters.rs`,
//! `tests/all/shared_recommendation_filters.rs`,
//! `tests/all/shared_resource_view.rs` and `tests/all/affected_account_filter.rs`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The source of this service's store, which holds every shared predicate and
/// the one census above each of them.
const STATE_SOURCE: &str = include_str!("../../src/state.rs");

/// One shared selection predicate: the type the rule is stated as, the
/// declaration its census sits above, and the predicate (if any) whose own
/// readers reach this one as well, because that predicate applies it rather than
/// restating its tests.
#[derive(Debug, Clone, Copy)]
struct Predicate {
    /// Named in every assertion, so a failure says which census drifted.
    name: &'static str,
    /// The line the census is printed above.
    declared_as: &'static str,
    /// The predicate whose readers reach this one too.
    reached_through: Option<&'static str>,
}

/// Every predicate of `src/state.rs` that more than one read selects with.
const PREDICATES: &[Predicate] = &[
    Predicate {
        name: "ResourceFilters",
        declared_as: "pub struct ResourceFilters<'request> {",
        reached_through: None,
    },
    Predicate {
        name: "AffectedAccountFilter",
        declared_as: "pub struct AffectedAccountFilter<'request> {",
        reached_through: None,
    },
    Predicate {
        name: "RecommendationFilters",
        declared_as: "pub struct RecommendationFilters<'request> {",
        reached_through: None,
    },
    Predicate {
        // Reached by the recommendation reads through
        // `RecommendationFilters::classification_filters`, so its readers are
        // the catalog's handler plus every reader of that predicate.
        name: "ClassificationFilters",
        declared_as: "pub struct ClassificationFilters<'request> {",
        reached_through: Some("RecommendationFilters"),
    },
];

/// This crate's `src/ops` directory, whose files are one per operation.
fn ops_directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ops")
}

/// `list_recommendations_for_resource` as the model spells the operation:
/// `ListRecommendationsForResource`.
fn operation_name(file_stem: &str) -> String {
    file_stem
        .split('_')
        .map(|word| {
            let mut characters = word.chars();
            match characters.next() {
                Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
                None => String::new(),
            }
        })
        .collect()
}

/// Every operation this crate implements, as (operation name, handler source),
/// read off `src/ops` — so no list of operations is kept in this suite either.
fn handlers() -> Vec<(String, String)> {
    let mut handlers: Vec<(String, String)> = std::fs::read_dir(ops_directory())
        .expect("this crate ships a src/ops directory")
        .map(|entry| entry.expect("a readable src/ops entry").path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|kind| kind == "rs"))
        .filter_map(|path| {
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .expect("a UTF-8 handler file name")
                .to_string();
            if stem == "mod" {
                return None;
            }
            let source = std::fs::read_to_string(&path).expect("a readable handler");
            Some((operation_name(&stem), source))
        })
        .collect();
    handlers.sort_by(|left, right| left.0.cmp(&right.0));
    assert!(
        !handlers.is_empty(),
        "case \"src/ops\": expected this crate to implement operations, got none"
    );
    handlers
}

/// The operations whose handler BUILDS `predicate` — the construction site a
/// read that selects with it carries.
fn builders_of(predicate: &str, handlers: &[(String, String)]) -> BTreeSet<String> {
    let site = format!("{predicate} {{");
    handlers
        .iter()
        .filter(|(_, source)| source.contains(&site))
        .map(|(operation, _)| operation.clone())
        .collect()
}

/// Every operation that selects with `predicate`: the ones whose handler builds
/// it, plus the readers of the predicate that applies it on their behalf.
fn readers_of(predicate: &Predicate, handlers: &[(String, String)]) -> BTreeSet<String> {
    let mut readers = builders_of(predicate.name, handlers);
    if let Some(reached_through) = predicate.reached_through {
        readers.extend(builders_of(reached_through, handlers));
    }
    readers
}

/// The doc comment printed directly above the line of `source` that carries
/// `signature`, its markers and indentation taken off and its lines joined, so a
/// census that wraps over many lines is read as the one statement it is. Empty
/// when the signature is not there or carries no doc at all.
fn doc_above(source: &str, signature: &str) -> String {
    let lines: Vec<&str> = source.lines().collect();
    let Some(index) = lines.iter().position(|line| line.contains(signature)) else {
        return String::new();
    };
    let mut doc: Vec<String> = Vec::new();
    for line in lines[..index].iter().rev() {
        let trimmed = line.trim_start();
        if let Some(body) = trimmed.strip_prefix("///") {
            doc.push(body.strip_prefix(' ').unwrap_or(body).to_string());
            continue;
        }
        // A derive or any other attribute sits between a doc and its item;
        // anything else ends the run.
        if trimmed.starts_with("#[") {
            continue;
        }
        break;
    }
    doc.reverse();
    doc.join(" ")
}

/// Whether `text` NAMES `operation` — the whole name, not a longer name it is
/// the head of, so a census that names only `ListRecommendations` is not read as
/// naming `ListRecommendationsForResource`.
fn names(text: &str, operation: &str) -> bool {
    let boundary = |character: Option<char>| {
        character.is_none_or(|character| !character.is_alphanumeric() && character != '_')
    };
    text.match_indices(operation).any(|(start, _)| {
        boundary(text[..start].chars().next_back())
            && boundary(text[start + operation.len()..].chars().next())
    })
}

/// The operations of `handlers` that `text` names.
fn named_in(text: &str, handlers: &[(String, String)]) -> BTreeSet<String> {
    handlers
        .iter()
        .map(|(operation, _)| operation)
        .filter(|operation| names(text, operation))
        .cloned()
        .collect()
}

/// Each predicate's one home enumerates EXACTLY the reads that select with it:
/// every reader is named there, and no operation that is not a reader is.
#[test]
fn each_shared_predicates_one_home_enumerates_the_reads_that_select_with_it() {
    let handlers = handlers();

    for predicate in PREDICATES {
        let case = format!("the census above {}", predicate.name);
        let census = doc_above(STATE_SOURCE, predicate.declared_as);
        assert!(
            !census.is_empty(),
            "case {case:?}: expected {:?} to carry a doc comment, got none",
            predicate.declared_as
        );

        let readers = readers_of(predicate, &handlers);
        assert!(
            readers.len() > 1,
            "case {case:?}: expected a predicate several reads share, got {readers:?}"
        );

        let named = named_in(&census, &handlers);
        let missing: Vec<&String> = readers.difference(&named).collect();
        assert!(
            missing.is_empty(),
            "case {case:?}: expected it to name every read that selects with the predicate \
             ({readers:?}), got {missing:?} unnamed"
        );
        let strangers: Vec<&String> = named.difference(&readers).collect();
        assert!(
            strangers.is_empty(),
            "case {case:?}: expected it to name only the reads that select with the predicate \
             ({readers:?}), got {strangers:?} named as well"
        );
    }
}

/// Every read that selects with a shared predicate points at that predicate's
/// one home from its own source, so the census and the code name each other.
#[test]
fn every_read_that_selects_with_a_shared_predicate_points_at_its_one_home() {
    let handlers = handlers();

    for predicate in PREDICATES {
        for reader in readers_of(predicate, &handlers) {
            let (_, source) = handlers
                .iter()
                .find(|(operation, _)| *operation == reader)
                .expect("a reader is one of this crate's handlers");
            // A read that reaches the predicate through another one points at
            // the predicate it builds; that predicate is what applies this one.
            let pointed_at = if builders_of(predicate.name, &handlers).contains(&reader) {
                predicate.name
            } else {
                predicate
                    .reached_through
                    .expect("an indirect reader has a predicate it reaches through")
            };
            let case = format!("{reader} selecting with {}", predicate.name);
            let path = format!("crate::state::{pointed_at}");
            assert!(
                source.contains(&path),
                "case {case:?}: expected the handler to name {path:?}, got no occurrence of it"
            );
        }
    }
}

/// The reading itself, over fabricated censuses that each differ from an
/// agreeing one in ONE way — so the readings above are assertions and not
/// artefacts of checks that pass everything.
#[test]
fn the_reading_tells_an_omission_from_a_complete_census() {
    let operations: Vec<(String, String)> = [
        "ListRecommendations",
        "ListOrganizationRecommendations",
        "ListRecommendationsForResource",
        "ListChecks",
    ]
    .iter()
    .map(|operation| ((*operation).to_string(), String::new()))
    .collect();

    // (the case, the census read, the operations it names)
    let censuses: [(&str, &str, &[&str]); 4] = [
        (
            "a census naming every reader",
            "the filters `ListRecommendations`, `ListOrganizationRecommendations` and \
             `ListRecommendationsForResource` cut their rows on",
            &[
                "ListOrganizationRecommendations",
                "ListRecommendations",
                "ListRecommendationsForResource",
            ],
        ),
        (
            "a census one reader short",
            "the filters BOTH recommendation listings cut their rows on: `ListRecommendations` \
             and `ListOrganizationRecommendations`",
            &["ListOrganizationRecommendations", "ListRecommendations"],
        ),
        (
            // The head of a longer operation name is not that operation: this
            // is the omission the stale censuses read as cover.
            "a census naming only the longer operation",
            "the filters `ListRecommendationsForResource` cuts its rows on",
            &["ListRecommendationsForResource"],
        ),
        (
            "a census naming nobody at all",
            "the filters a read cuts its rows on",
            &[],
        ),
    ];
    for (case, census, expected) in censuses {
        let named = named_in(census, &operations);
        let expected: BTreeSet<String> = expected.iter().map(|name| (*name).to_string()).collect();
        assert_eq!(
            named, expected,
            "case {case:?}: expected the reading to name {expected:?}, got {named:?}"
        );
    }

    // A doc comment is read off the item it is printed above, attributes and
    // all, and a signature the source does not carry reads as no doc rather than
    // as someone else's.
    let fabricated = concat!(
        "/// the census of the item below,\n",
        "/// stated over two lines.\n",
        "#[derive(Debug, Clone, Copy)]\n",
        "pub struct TheFilters<'request> {\n",
        "    pub status: Option<&'request str>,\n",
        "}\n",
    );
    assert_eq!(
        doc_above(fabricated, "pub struct TheFilters<'request> {"),
        "the census of the item below, stated over two lines.",
        "case \"a census printed above an item\": expected both lines joined, got {:?}",
        doc_above(fabricated, "pub struct TheFilters<'request> {")
    );
    assert_eq!(
        doc_above(fabricated, "pub struct NoSuchFilters<'request> {"),
        "",
        "case \"a declaration the source does not carry\": expected no doc at all, got {:?}",
        doc_above(fabricated, "pub struct NoSuchFilters<'request> {")
    );

    // An operation name is one word of a handler file name per `_`.
    for (stem, expected) in [
        (
            "list_recommendations_for_resource",
            "ListRecommendationsForResource",
        ),
        ("list_checks", "ListChecks"),
        (
            "batch_update_recommendation_resource_exclusion",
            "BatchUpdateRecommendationResourceExclusion",
        ),
    ] {
        let reported = operation_name(stem);
        assert_eq!(
            reported, expected,
            "case {stem:?}: expected the operation {expected}, got {reported}"
        );
    }
}
