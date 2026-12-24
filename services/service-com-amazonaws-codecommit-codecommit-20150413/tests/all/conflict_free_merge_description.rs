// SPDX-License-Identifier: CC0-1.0

//! What `DescribeMergeConflicts` answers for a merge that reconciles EVERYTHING, over
//! the wire, driven as awsJson1_1 requests through the router that serves the real
//! emulator.
//!
//! The rule under test: the operation reports on the merge of the two commit
//! specifiers, so a merge the evaluation finds no conflict in at all is reported as
//! that merge — the resolved source and destination tips and their merge base, with no
//! conflict metadata and no merge hunk — whatever path the request named, because no
//! path of such a merge conflicts and the file is not what is missing. Only where the
//! merge DOES conflict somewhere is a path that is not one of the conflicting ones
//! refused, as the file that has no conflict to describe
//! (`FileDoesNotExistException`, `errorKind client`, `httpError 400`;
//! `smithy_query(query="operation",operation="DescribeMergeConflicts")`).
//!
//! The rows span the ways a merge can have nothing left to reconcile rather than one
//! recorded request: neither side committed past the base, only one side did (either
//! one), the two sides changed different paths, added different paths, made the SAME
//! change, and changed lines that do not collide — the last of which reconciles
//! everything at `LINE_LEVEL` and not at `FILE_LEVEL`, so one fixture carries both
//! sides of the rule. Each row is asked about a path every side holds, a path only
//! one side holds, a path no side holds and a non-canonical spelling of the first,
//! under both merge options this report describes conflicts for and at both detail
//! levels (sent, and left out for the documented `FILE_LEVEL` default).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::repository_lifecycle::{emulator, error, ok, string_at};
use crate::unreferenced_merge_commits::{commit, Change};

/// The branch a merge is evaluated INTO, and the branch merged in.
const DESTINATION_BRANCH: &str = "main";
const SOURCE_BRANCH: &str = "feature";

/// `mergeOption` values this report describes conflicts for, from
/// `smithy_query(query="shape",shape="MergeOptionTypeEnum")`.
const SQUASH_MERGE: &str = "SQUASH_MERGE";
const THREE_WAY_MERGE: &str = "THREE_WAY_MERGE";

/// `conflictDetailLevel` values, from
/// `smithy_query(query="shape",shape="ConflictDetailLevelTypeEnum")`.
const FILE_LEVEL: &str = "FILE_LEVEL";
const LINE_LEVEL: &str = "LINE_LEVEL";

/// The HTTP status the model gives this operation's client errors
/// (`FileDoesNotExistException`: `errorKind client`, `httpError 400` [defaulted]).
const CLIENT_ERROR_STATUS: u16 = 400;

/// A file long enough for the two sides to edit lines that sit apart.
const SEVEN_LINES: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";
const FIRST_LINE_FROM_SOURCE: &str = "ONE\ntwo\nthree\nfour\nfive\nsix\nseven\n";
const LAST_LINE_FROM_DESTINATION: &str = "one\ntwo\nthree\nfour\nfive\nsix\nSEVEN\n";

/// One merge: what the base commit holds, what each side committed on top of it, the
/// detail levels at which the merge reconciles everything, and the path it conflicts
/// at where it does not.
struct Row {
    case: &'static str,
    base: Vec<(&'static str, &'static str)>,
    destination: Vec<Change>,
    source: Vec<Change>,
    /// The detail levels at which this merge leaves nothing to resolve.
    clean_at: Vec<&'static str>,
    /// The path this merge conflicts at, at a detail level outside `clean_at`.
    conflicting: Option<&'static str>,
}

/// The merges under test. Every row's base holds `a.txt`, so one path is held by all
/// three sides of every merge.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "neither side committed past the base, so both specifiers resolve to it",
            base: vec![("a.txt", "alpha\n")],
            destination: Vec::new(),
            source: Vec::new(),
            clean_at: vec![FILE_LEVEL, LINE_LEVEL],
            conflicting: None,
        },
        Row {
            case: "only the source committed, so the destination can advance to it",
            base: vec![("a.txt", "alpha\n")],
            destination: Vec::new(),
            source: vec![Change::Put("a.txt", "alpha, from the source\n")],
            clean_at: vec![FILE_LEVEL, LINE_LEVEL],
            conflicting: None,
        },
        Row {
            case: "only the destination committed, so the source brings nothing",
            base: vec![("a.txt", "alpha\n")],
            destination: vec![Change::Put("a.txt", "alpha, from the destination\n")],
            source: Vec::new(),
            clean_at: vec![FILE_LEVEL, LINE_LEVEL],
            conflicting: None,
        },
        Row {
            case: "each side changed a path the other left alone",
            base: vec![("a.txt", "alpha\n"), ("dir/b.txt", "bee\n")],
            destination: vec![Change::Put("a.txt", "alpha, from the destination\n")],
            source: vec![Change::Put("dir/b.txt", "bee, from the source\n")],
            clean_at: vec![FILE_LEVEL, LINE_LEVEL],
            conflicting: None,
        },
        Row {
            case: "each side added a path of its own",
            base: vec![("a.txt", "alpha\n")],
            destination: vec![Change::Put("from-destination.txt", "added there\n")],
            source: vec![Change::Put("from-source.txt", "added here\n")],
            clean_at: vec![FILE_LEVEL, LINE_LEVEL],
            conflicting: None,
        },
        Row {
            case: "both sides made the same change to the same path",
            base: vec![("a.txt", "alpha\n")],
            destination: vec![Change::Put("a.txt", "agreed\n")],
            source: vec![Change::Put("a.txt", "agreed\n")],
            clean_at: vec![FILE_LEVEL, LINE_LEVEL],
            conflicting: None,
        },
        Row {
            // "If LINE_LEVEL is specified, a conflict is considered not mergeable if
            // the same file in both branches has differences on the same line":
            // these two sides changed lines that sit apart, so the merge reconciles
            // everything at LINE_LEVEL, while FILE_LEVEL judges the file as a whole
            // and does not.
            case: "each side changed a line of one path the other left alone",
            base: vec![("a.txt", "alpha\n"), ("multi.txt", SEVEN_LINES)],
            destination: vec![Change::Put("multi.txt", LAST_LINE_FROM_DESTINATION)],
            source: vec![Change::Put("multi.txt", FIRST_LINE_FROM_SOURCE)],
            clean_at: vec![LINE_LEVEL],
            conflicting: Some("multi.txt"),
        },
    ]
}

/// The three commits one row's fixture wrote.
struct Fixture {
    base: String,
    source: String,
    destination: String,
}

/// Build one row's repository: the base commit on the destination branch, the source
/// branch at it, and then each side's commit where the row has one.
async fn fixture(router: &MultiServiceRouter, repository: &str, row: &Row) -> Fixture {
    ok(
        router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let base_changes: Vec<Change> = row
        .base
        .iter()
        .map(|&(path, content)| Change::Put(path, content))
        .collect();
    let base = commit(
        router,
        repository,
        DESTINATION_BRANCH,
        None,
        &base_changes,
        "the base commit",
    )
    .await;
    ok(
        router,
        "CreateBranch",
        &json!({
            "repositoryName": repository,
            "branchName": SOURCE_BRANCH,
            "commitId": base,
        }),
    )
    .await;
    let destination = if row.destination.is_empty() {
        base.clone()
    } else {
        commit(
            router,
            repository,
            DESTINATION_BRANCH,
            Some(&base),
            &row.destination,
            "a commit on the destination",
        )
        .await
    };
    let source = if row.source.is_empty() {
        base.clone()
    } else {
        commit(
            router,
            repository,
            SOURCE_BRANCH,
            Some(&base),
            &row.source,
            "a commit on the source",
        )
        .await
    };
    Fixture {
        base,
        source,
        destination,
    }
}

/// A `DescribeMergeConflicts` request naming the two branches and one path.
fn request(repository: &str, path: &str, merge_option: &str, detail_level: Option<&str>) -> Value {
    let mut input = json!({
        "repositoryName": repository,
        "sourceCommitSpecifier": SOURCE_BRANCH,
        "destinationCommitSpecifier": DESTINATION_BRANCH,
        "mergeOption": merge_option,
        "filePath": path,
    });
    if let Some(detail_level) = detail_level {
        input["conflictDetailLevel"] = json!(detail_level);
    }
    input
}

/// The paths every row is asked about: one all three sides hold, one only the source
/// holds (where the row's source added it), one no side holds at all, and a
/// non-canonical spelling of the first, which addresses the same file.
const ASKED_PATHS: [&str; 4] = ["a.txt", "from-source.txt", "nowhere.txt", "/a.txt"];

/// Assert one conflict-free report: the merge it evaluated, and no conflict.
fn assert_conflict_free(case: &str, payload: &Value, fixture: &Fixture) {
    assert_eq!(
        payload.get("mergeHunks"),
        Some(&json!([])),
        "case {case:?}: a merge with nothing to reconcile reports no hunk, got {payload}"
    );
    for (member, expected) in [
        ("sourceCommitId", &fixture.source),
        ("destinationCommitId", &fixture.destination),
        ("baseCommitId", &fixture.base),
    ] {
        assert_eq!(
            payload.get(member).and_then(Value::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected the {member} {expected}, got {payload}"
        );
    }
    assert!(
        payload.get("nextToken").is_none(),
        "case {case:?}: a report that resumes nowhere carries no token, got {payload}"
    );

    // No conflicting path is described: the metadata names no path, counts no
    // conflict and reports no facet in disagreement.
    let metadata = payload
        .get("conflictMetadata")
        .unwrap_or_else(|| panic!("case {case:?}: expected a conflictMetadata in {payload}"));
    for member in [
        "filePath",
        "fileSizes",
        "fileModes",
        "objectTypes",
        "isBinaryFile",
        "mergeOperations",
    ] {
        assert!(
            metadata.get(member).is_none(),
            "case {case:?}: a merge with no conflicting path describes none, so the \
             metadata carries no {member}, got {metadata}"
        );
    }
    assert_eq!(
        metadata
            .get("numberOfConflicts")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        0,
        "case {case:?}: expected no counted conflict, got {metadata}"
    );
    for member in ["contentConflict", "fileModeConflict", "objectTypeConflict"] {
        assert!(
            !metadata
                .get(member)
                .and_then(Value::as_bool)
                .unwrap_or(false),
            "case {case:?}: expected no {member}, got {metadata}"
        );
    }
}

/// Is this merge, at this detail level, one the shared evaluation reconciles? Read
/// back through `GetMergeConflicts`, which answers the same evaluation, so the report
/// under test is checked against the service's own verdict rather than only the
/// fixture's intent.
async fn is_mergeable(
    router: &MultiServiceRouter,
    repository: &str,
    merge_option: &str,
    detail_level: Option<&str>,
) -> bool {
    let mut input = request(repository, "a.txt", merge_option, detail_level);
    input.as_object_mut().expect("an object").remove("filePath");
    let payload = ok(router, "GetMergeConflicts", &input).await;
    payload
        .get("mergeable")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| panic!("expected a mergeable verdict in {payload}"))
}

#[tokio::test]
async fn a_merge_with_nothing_to_reconcile_is_reported_rather_than_refused() {
    let router = emulator();
    for (index, row) in rows().into_iter().enumerate() {
        let repository = format!("clean-merge-{index}");
        let fixture = fixture(&router, &repository, &row).await;

        // The detail level is sent, and also left out to exercise the FILE_LEVEL
        // default the member documents.
        for sent_level in [None, Some(FILE_LEVEL), Some(LINE_LEVEL)] {
            let level = sent_level.unwrap_or(FILE_LEVEL);
            for merge_option in [SQUASH_MERGE, THREE_WAY_MERGE] {
                let case = format!("{} [{level}, {merge_option}]", row.case);
                let clean = row.clean_at.contains(&level);
                assert_eq!(
                    is_mergeable(&router, &repository, merge_option, sent_level).await,
                    clean,
                    "case {case:?}: the fixture must build a merge that reconciles \
                     {clean} at this level"
                );
                if !clean {
                    continue;
                }
                for path in ASKED_PATHS {
                    let case = format!("{case} asked about {path:?}");
                    let payload = ok(
                        &router,
                        "DescribeMergeConflicts",
                        &request(&repository, path, merge_option, sent_level),
                    )
                    .await;
                    assert_conflict_free(&case, &payload, &fixture);
                }
            }
        }
    }
}

#[tokio::test]
async fn a_merge_that_does_conflict_still_refuses_a_path_it_has_no_conflict_at() {
    let router = emulator();
    for (index, row) in rows()
        .into_iter()
        .enumerate()
        .filter(|(_, row)| row.conflicting.is_some())
    {
        let conflicting = row.conflicting.expect("a conflicting path");
        let repository = format!("conflicting-merge-{index}");
        let fixture = fixture(&router, &repository, &row).await;

        for level in [FILE_LEVEL, LINE_LEVEL] {
            if row.clean_at.contains(&level) {
                continue;
            }
            for merge_option in [SQUASH_MERGE, THREE_WAY_MERGE] {
                let case = format!("{} [{level}, {merge_option}]", row.case);

                // The path the merge conflicts at is described, and names itself.
                let payload = ok(
                    &router,
                    "DescribeMergeConflicts",
                    &request(&repository, conflicting, merge_option, Some(level)),
                )
                .await;
                assert_eq!(
                    string_at(&payload, "/conflictMetadata/filePath"),
                    conflicting,
                    "case {case:?}: expected the conflicting path described, got {payload}"
                );
                assert_eq!(
                    payload.get("sourceCommitId").and_then(Value::as_str),
                    Some(fixture.source.as_str()),
                    "case {case:?}: expected the source tip {}, got {payload}",
                    fixture.source
                );

                // Every other path of the same merge has no conflict to describe.
                for path in ASKED_PATHS {
                    let answered = error(
                        &router,
                        "DescribeMergeConflicts",
                        &request(&repository, path, merge_option, Some(level)),
                        CLIENT_ERROR_STATUS,
                    )
                    .await;
                    assert_eq!(
                        answered, "FileDoesNotExistException",
                        "case {case:?}: a path this merge has no conflict at has no \
                         conflict to describe, got {answered} for {path:?}"
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn describing_a_conflict_free_merge_changes_nothing_a_later_caller_sees() {
    let router = emulator();
    let repository = "clean-merge-unchanged";
    let row = Row {
        case: "each side changed a path the other left alone",
        base: vec![("a.txt", "alpha\n")],
        destination: vec![Change::Put("a.txt", "alpha, from the destination\n")],
        source: Vec::new(),
        clean_at: vec![FILE_LEVEL, LINE_LEVEL],
        conflicting: None,
    };
    let fixture = fixture(&router, repository, &row).await;
    let input = request(repository, "a.txt", THREE_WAY_MERGE, Some(FILE_LEVEL));

    let before = ok(&router, "DescribeMergeConflicts", &input).await;
    assert_conflict_free("the first read", &before, &fixture);
    let after = ok(&router, "DescribeMergeConflicts", &input).await;
    assert_eq!(
        after, before,
        "case \"read twice\": a report of a merge reads stored state and writes \
         nothing, so the second read answers the first's report, got {after} and {before}"
    );

    // And the two branches still sit where the fixture left them.
    for (branch, expected) in [
        (DESTINATION_BRANCH, &fixture.destination),
        (SOURCE_BRANCH, &fixture.source),
    ] {
        let read = ok(
            &router,
            "GetBranch",
            &json!({ "repositoryName": repository, "branchName": branch }),
        )
        .await;
        assert_eq!(
            string_at(&read, "/branch/commitId"),
            *expected,
            "case {branch:?}: expected the branch still at {expected}, got {read}"
        );
    }
}
