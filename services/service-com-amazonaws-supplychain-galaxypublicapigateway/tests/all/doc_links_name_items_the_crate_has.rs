// SPDX-License-Identifier: CC0-1.0

//! Every intra-doc link in this crate's own sources names something the crate HAS.
//!
//! THE RULE UNDER TEST: a bracketed doc reference into this crate — ``[`name`]``,
//! ``[`Self::member`]``, ``[`crate::module::Item::member`]`` — names an item the crate's own code
//! carries, so a reader following it arrives somewhere. A reference whose path names nothing
//! resolves to nothing: rustdoc reports it as a broken intra-doc link, and the sentence around it
//! points the next reader at a rule that is not where the sentence says it is.
//!
//! WHY THAT IS PINNED HERE. This crate's method is to state each rule once and to LINK every other
//! site to that one statement, so the links are load-bearing documentation rather than decoration;
//! nothing in `cargo check`, `cargo clippy` or the test run resolves them, and a renamed item
//! leaves every reference to its old name silently dangling. This suite is what fails instead.
//!
//! HOW A REFERENCE IS JUDGED, so no expectation is restated here: the names the crate has are read
//! off the crate's own CODE — every file under `src/`, with the comments taken out — and a
//! reference is satisfied when each segment of its path appears there. Every file under `src/` is
//! found on disk, so a module added later is judged too, and a reference rooted in a DEPENDENCY
//! (`std`, or a crate this crate's `Cargo.toml` declares) is left to rustdoc, which resolves it
//! against that crate rather than against this one.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// The crate's source root: the tree whose doc comments are judged, and whose code they are
/// judged against.
const SRC_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src");

/// The crate's manifest, read for the dependency names a doc reference may be rooted in.
const MANIFEST_PATH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");

/// The path keywords a reference may carry that name no item at all.
const PATH_KEYWORDS: [&str; 4] = ["crate", "self", "super", "Self"];

/// The roots every crate can reach without declaring them.
const IMPLICIT_CRATE_ROOTS: [&str; 3] = ["std", "core", "alloc"];

/// Every `.rs` file under `src`, in path order.
fn source_files() -> Vec<PathBuf> {
    let mut files = Vec::new();
    collect_source_files(Path::new(SRC_DIR), &mut files);
    files.sort();
    assert!(
        !files.is_empty(),
        "the crate's sources must be readable at {SRC_DIR}"
    );
    files
}

/// Adds every `.rs` file at or under `dir` to `files`.
fn collect_source_files(dir: &Path, files: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir)
        .unwrap_or_else(|error| panic!("{} must be readable: {error}", dir.display()));
    for entry in entries {
        let path = entry
            .unwrap_or_else(|error| panic!("{} must be readable: {error}", dir.display()))
            .path();
        if path.is_dir() {
            collect_source_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

/// The text of every documentation line of `source` — the `///` and `//!` lines, which are where
/// an intra-doc reference can appear.
fn documentation(source: &str) -> String {
    let mut text = String::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed
            .strip_prefix("///")
            .or_else(|| trimmed.strip_prefix("//!"))
        {
            text.push_str(rest);
            text.push('\n');
        }
    }
    text
}

/// The CODE of `source`: the lines that are not comments. A comment is left out whole, so a name
/// that appears only inside prose — the defect this suite is about — is not mistaken for a name
/// the crate has.
fn code(source: &str) -> String {
    let mut text = String::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") {
            continue;
        }
        // A trailing comment goes too, unless the line opens a string literal before it, where
        // `//` can be part of the value rather than the start of a comment.
        let kept = match line.find("//") {
            Some(at) if !line[..at].contains('"') => &line[..at],
            _ => line,
        };
        text.push_str(kept);
        text.push('\n');
    }
    text
}

/// Every identifier-shaped word of `text`.
fn identifiers(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut word = String::new();
    for character in text.chars() {
        if character.is_alphanumeric() || character == '_' {
            word.push(character);
        } else if !word.is_empty() {
            found.insert(std::mem::take(&mut word));
        }
    }
    if !word.is_empty() {
        found.insert(word);
    }
    found
}

/// Every bracketed doc reference in `documentation`: the path inside each ``[`…`]``.
fn doc_references(documentation: &str) -> Vec<String> {
    let mut references = Vec::new();
    for line in documentation.lines() {
        let mut rest = line;
        while let Some(start) = rest.find("[`") {
            let after = &rest[start + 2..];
            let Some(end) = after.find("`]") else {
                break;
            };
            references.push(after[..end].to_string());
            rest = &after[end + 2..];
        }
    }
    references
}

/// Whether `segment` is written as a Rust identifier.
fn is_identifier(segment: &str) -> bool {
    let mut characters = segment.chars();
    characters
        .next()
        .is_some_and(|first| first.is_alphabetic() || first == '_')
        && characters.all(|character| character.is_alphanumeric() || character == '_')
}

/// The segments of `reference` that must name something in THIS crate, or `None` when the
/// reference is not this crate's to resolve: a path rooted in a dependency, which rustdoc resolves
/// against that crate, or a code span that is no path at all.
fn local_segments<'a>(reference: &'a str, crate_roots: &BTreeSet<String>) -> Option<Vec<&'a str>> {
    let path = reference.strip_prefix("::").unwrap_or(reference);
    let segments: Vec<&str> = path.split("::").collect();
    if !segments.iter().all(|segment| is_identifier(segment)) {
        return None;
    }
    let root = *segments.first()?;
    if segments.len() > 1 && crate_roots.contains(root) {
        return None;
    }
    Some(
        segments
            .into_iter()
            .filter(|segment| !PATH_KEYWORDS.contains(segment))
            .collect(),
    )
}

/// The crate roots a doc reference may be rooted in: the dependency names this crate's manifest
/// declares, written as the Rust path segment each becomes, plus the implicit roots.
fn crate_roots() -> BTreeSet<String> {
    let manifest = std::fs::read_to_string(MANIFEST_PATH)
        .unwrap_or_else(|error| panic!("{MANIFEST_PATH} must be readable: {error}"));
    let mut roots: BTreeSet<String> = IMPLICIT_CRATE_ROOTS
        .iter()
        .map(|root| (*root).to_string())
        .collect();
    let mut in_dependencies = false;
    for line in manifest.lines() {
        let trimmed = line.trim();
        if let Some(section) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            in_dependencies = section.ends_with("dependencies");
            continue;
        }
        if !in_dependencies || trimmed.starts_with('#') {
            continue;
        }
        if let Some((name, _)) = trimmed.split_once('=') {
            roots.insert(name.trim().replace('-', "_"));
        }
    }
    roots
}

/// The segments of `reference` that name nothing the crate's code carries.
fn unresolved_segments(
    reference: &str,
    crate_roots: &BTreeSet<String>,
    known: &BTreeSet<String>,
) -> Vec<String> {
    let Some(segments) = local_segments(reference, crate_roots) else {
        return Vec::new();
    };
    segments
        .into_iter()
        .filter(|segment| !known.contains(*segment))
        .map(|segment| segment.to_string())
        .collect()
}

/// THE RULE, over every doc reference the crate's own sources carry: each names something the
/// crate's code has.
#[test]
fn every_doc_reference_names_something_the_crate_has() {
    let files = source_files();
    let sources: Vec<(PathBuf, String)> = files
        .into_iter()
        .map(|path| {
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|error| panic!("{} must be readable: {error}", path.display()));
            (path, text)
        })
        .collect();

    let mut known = BTreeSet::new();
    for (_, text) in &sources {
        known.extend(identifiers(&code(text)));
    }
    let roots = crate_roots();

    let mut judged = 0_usize;
    let mut dangling: Vec<String> = Vec::new();
    for (path, text) in &sources {
        let file = path
            .strip_prefix(SRC_DIR)
            .unwrap_or(path.as_path())
            .display()
            .to_string();
        for reference in doc_references(&documentation(text)) {
            if local_segments(&reference, &roots).is_none() {
                continue;
            }
            judged += 1;
            let missing = unresolved_segments(&reference, &roots, &known);
            if !missing.is_empty() {
                dangling.push(format!("src/{file}: [`{reference}`] names {missing:?}"));
            }
        }
    }

    assert!(
        dangling.is_empty(),
        "every doc reference into this crate names an item the crate's code carries, \
         so a reader following it arrives somewhere; these name nothing: {dangling:#?}"
    );
    // The census is only worth its assertion if it saw the crate's references at all: the sources
    // carry hundreds, so a count anywhere near zero means the reader above stopped reading.
    assert!(
        judged > 100,
        "the crate's sources carry hundreds of doc references into this crate, judged {judged}"
    );
}

/// One row of the judgement table: a reference as a doc comment writes it, and what the rule says
/// of it against the code below.
struct Row {
    /// What the row covers.
    case: &'static str,
    /// The reference, as it appears inside ``[`…`]``.
    reference: &'static str,
    /// The segments the rule must report as naming nothing — empty for a reference that resolves
    /// or that is not this crate's to resolve.
    unresolved: &'static [&'static str],
}

/// Stand-in CODE for the judgement table: the shapes a reference can be rooted in, written out so
/// the rows are read against a known set of names rather than against the whole crate.
const SAMPLE_CODE: &str = r#"
pub mod state {
    pub struct Record {
        pub dataset_id: String,
    }
    impl Record {
        pub fn touch(&mut self) {}
    }
    pub fn flow_dataset_end_type(identifier: &str) -> String {
        identifier.to_string()
    }
}
"#;

/// The rows span the forms a reference takes in this crate: a bare item name, a member path, a
/// `Self` path, a `crate`-rooted path, a path rooted in a dependency, and a code span that is no
/// path at all — each in a form that resolves and, where the form can dangle, one that does not.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a bare item name the code defines",
            reference: "flow_dataset_end_type",
            unresolved: &[],
        },
        Row {
            case: "a bare name the code does not carry",
            reference: "flow_dataset_end_identity",
            unresolved: &["flow_dataset_end_identity"],
        },
        Row {
            case: "a member path whose type and member both exist",
            reference: "Record::dataset_id",
            unresolved: &[],
        },
        Row {
            case: "a member path whose member does not exist",
            reference: "Record::status_override",
            unresolved: &["status_override"],
        },
        Row {
            case: "a Self path to an existing member",
            reference: "Self::touch",
            unresolved: &[],
        },
        Row {
            case: "a Self path to a member that does not exist",
            reference: "Self::untouch",
            unresolved: &["untouch"],
        },
        Row {
            case: "a crate-rooted path through a module",
            reference: "crate::state::Record::touch",
            unresolved: &[],
        },
        Row {
            case: "a crate-rooted path through a module that does not exist",
            reference: "crate::lake::Record::touch",
            unresolved: &["lake"],
        },
        Row {
            case: "a path rooted in a declared dependency",
            reference: "serde_json::Value",
            unresolved: &[],
        },
        Row {
            case: "an absolute path rooted in a declared dependency",
            reference: "::service_common::data_plane_addressing::served_endpoint_authority",
            unresolved: &[],
        },
        Row {
            case: "a path rooted in the standard library",
            reference: "std::time::SystemTime",
            unresolved: &[],
        },
        Row {
            case: "a code span that is no path",
            reference: "DataLakeDataset$datasetId",
            unresolved: &[],
        },
    ]
}

/// The judgement itself, over the forms a reference takes: the rule reports exactly the segments
/// that name nothing, and nothing else — so the census above is neither blind to a dangling
/// reference nor noisy about a sound one.
#[test]
fn a_reference_is_judged_by_the_names_the_code_carries() {
    let known = identifiers(&code(SAMPLE_CODE));
    let roots = crate_roots();
    for row in rows() {
        let actual = unresolved_segments(row.reference, &roots, &known);
        let expected: Vec<String> = row.unresolved.iter().map(|s| (*s).to_string()).collect();
        assert_eq!(
            actual, expected,
            "case {:?}: [`{}`] names nothing at {expected:?}, got {actual:?}",
            row.case, row.reference
        );
    }
}

/// A name that appears ONLY in prose is not a name the crate has: the code reader leaves comments
/// out, which is what makes a dangling reference visible at all.
#[test]
fn a_name_only_prose_carries_is_not_a_name_the_code_carries() {
    let source = "\
/// Decided by [`flow_dataset_end_identity`], which this file documents but does not define.
// flow_dataset_end_identity is named in an ordinary comment too.
pub fn flow_dataset_end_type() {} // and in a trailing comment: flow_dataset_end_identity
";
    let known = identifiers(&code(source));
    assert!(
        known.contains("flow_dataset_end_type"),
        "the defined function is a name the code carries, got {known:?}"
    );
    assert!(
        !known.contains("flow_dataset_end_identity"),
        "a name only comments carry is not a name the code carries, got {known:?}"
    );
    let references = doc_references(&documentation(source));
    assert_eq!(
        references,
        vec!["flow_dataset_end_identity".to_string()],
        "the doc line's one bracketed reference is read out of it, got {references:?}"
    );
}
