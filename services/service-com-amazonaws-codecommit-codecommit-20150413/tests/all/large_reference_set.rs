// SPDX-License-Identifier: CC0-1.0

//! A repository whose whole `refs/heads` namespace arrives in ONE git push, and the
//! `ListBranches` walk of it.
//!
//! The rule under test: CodeCommit publishes no limit on the branches of a repository,
//! so a single `git push refs/heads/*:refs/heads/*` of a repository's entire reference
//! namespace creates every one of those references, each branch is then readable at the
//! commit its reference was pushed at, and `ListBranches` hands the set back page by
//! page — every name exactly once across the pages, each page but the last full — with a
//! `nextToken` the service never issued refused as
//! `InvalidContinuationTokenException`.
//!
//! The rows differ along what the rule generalises over: how large the reference set is
//! relative to one page (exactly one page, one past it, and the kind of set a mirrored
//! repository really carries), and how the references are distributed over the commits
//! they name (every reference at the same commit, or spread over two). Nothing here
//! assumes the page size: it is read from
//! `crate::ops::list_branches::PAGE_SIZE`, and the counts are computed from it.
//!
//! The push is driven as the git smart-HTTP `receive-pack` request a git client sends,
//! at the clone URL `CreateRepository` announced, through the same router the emulator
//! serves — one request carrying every reference, which is what git does for a refspec
//! matching many references.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::json;
use service_com_amazonaws_codecommit_codecommit_20150413::ops::list_branches::PAGE_SIZE;
use service_com_amazonaws_codecommit_codecommit_20150413::state::MAX_BRANCHES_PER_REPOSITORY;
use smithy_server_runtime::MultiServiceRouter;

use crate::branch_listing::list_all;
use crate::git_transport::{
    command, commit_with_identities, id_of, parse_pkts, push_body, rpc, snapshot_objects, Object,
    NULL_ID,
};
use crate::harness::error_with_message;
use crate::repository_lifecycle::{emulator, ok, string_at};

/// The HTTP status the continuation-token refusal models
/// (`smithy_query(query="operation",operation="ListBranches")` reports `errorKind`
/// client, `httpError` 400 for `InvalidContinuationTokenException`).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The two commits the pushed references point at: a root commit and its child, each
/// over a one-file snapshot, with every object the pair is made of.
fn two_commits() -> (String, String, Vec<Object>) {
    let author = "Pusher <pusher@example.com> 1770000000 +0000";
    let committer = "Pusher <pusher@example.com> 1770000060 +0000";

    let mut first: BTreeMap<String, (String, Vec<u8>)> = BTreeMap::new();
    first.insert(
        "f.txt".to_string(),
        ("100644".to_string(), b"base\n".to_vec()),
    );
    let (first_root, mut objects) = snapshot_objects(&first);
    let base = commit_with_identities(&first_root, &[], "base", author, committer);
    let base_id = id_of(&base);
    objects.push(base);

    let mut second: BTreeMap<String, (String, Vec<u8>)> = BTreeMap::new();
    second.insert(
        "f.txt".to_string(),
        ("100644".to_string(), b"second\n".to_vec()),
    );
    let (second_root, second_objects) = snapshot_objects(&second);
    objects.extend(second_objects);
    let child = commit_with_identities(
        &second_root,
        std::slice::from_ref(&base_id),
        "second",
        author,
        committer,
    );
    let child_id = id_of(&child);
    objects.push(child);

    (base_id, child_id, objects)
}

/// The reference names one case pushes, numbered so that the name order and the order
/// they are pushed in differ.
fn reference_names(count: usize) -> Vec<String> {
    (0..count)
        .rev()
        .map(|index| format!("mirror/{index:05}"))
        .collect()
}

/// How a case spreads its references over the two commits it pushes.
#[derive(Clone, Copy, Debug)]
enum Spread {
    /// Every reference at the root commit.
    AtOneCommit,
    /// Every other reference at the child commit instead — what a mirrored namespace
    /// looks like, where branches sit at different commits.
    OverTwoCommits,
}

impl Spread {
    /// The commit the reference pushed `push_index`th points at.
    fn tip<'a>(self, push_index: usize, base: &'a str, child: &'a str) -> &'a str {
        match self {
            Self::AtOneCommit => base,
            Self::OverTwoCommits if push_index.is_multiple_of(2) => base,
            Self::OverTwoCommits => child,
        }
    }
}

/// Push `names` in ONE receive-pack request, each at the commit `spread` gives it, and
/// assert every command was accepted.
async fn push_every_reference(
    router: &MultiServiceRouter,
    clone_url: &str,
    names: &[String],
    commits: (&str, &str),
    spread: Spread,
    objects: &[Object],
    case: &str,
) {
    let (base, child) = commits;
    let commands: Vec<Vec<u8>> = names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            command(
                NULL_ID,
                spread.tip(index, base, child),
                &format!("refs/heads/{name}"),
                // git negotiates the capabilities on the FIRST command line only.
                if index == 0 { "report-status" } else { "" },
            )
        })
        .collect();

    let reply = rpc(
        router,
        clone_url,
        "git-receive-pack",
        push_body(&commands, objects),
    )
    .await;
    assert_eq!(
        reply.status,
        200,
        "case {case:?}: one push of {} references must be served, got {:?}",
        names.len(),
        String::from_utf8_lossy(&reply.body)
    );
    let (report, _) = parse_pkts(&reply.body);
    assert_eq!(
        report.first().map(String::as_str),
        Some("unpack ok\n"),
        "case {case:?}: the pack must unpack, got {:?}",
        report.first()
    );
    let refused: Vec<&String> = report
        .iter()
        .filter(|line| line.starts_with("ng "))
        .collect();
    assert!(
        refused.is_empty(),
        "case {case:?}: every reference of one push must be accepted, {} were refused: {:?}",
        refused.len(),
        &refused[..refused.len().min(4)]
    );
    let accepted = report.iter().filter(|line| line.starts_with("ok ")).count();
    assert_eq!(
        accepted,
        names.len(),
        "case {case:?}: expected {} accepted references, got {accepted}",
        names.len()
    );
}

/// One push of a whole reference namespace lands every reference, `ListBranches`
/// followed to the end reports each exactly once in name order, and `GetBranch` reports
/// each sampled branch at the commit its reference was pushed at.
#[tokio::test]
async fn one_push_of_a_whole_reference_namespace_is_listed_and_read_back() {
    let (base_id, child_id, objects) = two_commits();
    let commits = (base_id.as_str(), child_id.as_str());

    let cases: [(&str, usize, Spread); 3] = [
        (
            "exactly one page, all at one commit",
            PAGE_SIZE,
            Spread::AtOneCommit,
        ),
        (
            "one past a page, over two commits",
            PAGE_SIZE + 1,
            Spread::OverTwoCommits,
        ),
        (
            "a mirrored namespace, over two commits",
            PAGE_SIZE + 201,
            Spread::OverTwoCommits,
        ),
    ];

    for (case, count, spread) in cases {
        assert!(
            count <= MAX_BRANCHES_PER_REPOSITORY,
            "case {case:?}: {count} references must be inside the store's bound of \
             {MAX_BRANCHES_PER_REPOSITORY}"
        );
        let router = emulator();
        let repository = "mirrored";
        let created = ok(
            &router,
            "CreateRepository",
            &json!({ "repositoryName": repository }),
        )
        .await;
        let clone_url = string_at(&created, "/repositoryMetadata/cloneUrlHttp");

        let names = reference_names(count);
        push_every_reference(
            &router,
            &clone_url,
            &names,
            commits,
            spread,
            &objects,
            case,
        )
        .await;

        // The listing, followed to the end: the whole set, in name order, each name
        // once, in pages that are full but for the last.
        let (listed, sizes) = list_all(&router, repository, case).await;
        let expected: Vec<String> = {
            let mut sorted = names.clone();
            sorted.sort();
            sorted
        };
        assert_eq!(
            listed, expected,
            "case {case:?}: every pushed reference, once, in name order; got {} names \
             against {}",
            listed.len(),
            expected.len()
        );
        assert_eq!(
            listed.iter().collect::<BTreeSet<&String>>().len(),
            count,
            "case {case:?}: no name may be reported twice, got {} names",
            listed.len()
        );
        let pages = count.div_ceil(PAGE_SIZE);
        assert_eq!(
            sizes.len(),
            pages,
            "case {case:?}: {count} names fill {pages} page(s) of {PAGE_SIZE}, got {sizes:?}"
        );
        assert!(
            sizes[..sizes.len() - 1].iter().all(|size| *size == PAGE_SIZE),
            "case {case:?}: every page but the last is full, got {sizes:?}"
        );

        // Each sampled branch reads back at the commit its reference was pushed at: the
        // first and last of the set, the names either side of the page boundary, and one
        // from the middle.
        let sampled = [0usize, 1, PAGE_SIZE - 1, PAGE_SIZE / 2, count - 1];
        for position in sampled {
            let name = &expected[position];
            // `expected` is the name order; the tip was chosen by the PUSH order, which
            // `reference_names` reversed.
            let pushed_at = spread.tip(count - 1 - position, commits.0, commits.1);
            let read = ok(
                &router,
                "GetBranch",
                &json!({ "repositoryName": repository, "branchName": name }),
            )
            .await;
            assert_eq!(
                string_at(&read, "/branch/commitId"),
                pushed_at,
                "case {case:?}: branch {name:?} must report the commit it was pushed at"
            );
            assert_eq!(
                string_at(&read, "/branch/branchName"),
                *name,
                "case {case:?}: branch {name:?} must report its own name"
            );
        }
    }
}

/// A `nextToken` this service never issued is refused — on the very repository whose
/// listing really does hand tokens out, so the refusal is about the token rather than
/// about there being nothing to page.
#[tokio::test]
async fn a_token_the_listing_never_issued_is_refused_on_a_paged_repository() {
    let (base_id, child_id, objects) = two_commits();
    let router = emulator();
    let repository = "mirrored-tokens";
    let created = ok(
        &router,
        "CreateRepository",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let clone_url = string_at(&created, "/repositoryMetadata/cloneUrlHttp");

    let case = "a repository of more than one page";
    let names = reference_names(PAGE_SIZE + 7);
    push_every_reference(
        &router,
        &clone_url,
        &names,
        (&base_id, &child_id),
        Spread::AtOneCommit,
        &objects,
        case,
    )
    .await;

    // The token the listing DID issue resumes it, which is what makes the rows below a
    // statement about unissued tokens.
    let first = ok(
        &router,
        "ListBranches",
        &json!({ "repositoryName": repository }),
    )
    .await;
    let issued = string_at(&first, "/nextToken");
    let resumed = ok(
        &router,
        "ListBranches",
        &json!({ "repositoryName": repository, "nextToken": issued }),
    )
    .await;
    assert_eq!(
        resumed
            .pointer("/branches")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(names.len() - PAGE_SIZE),
        "case {case:?}: the issued token must resume the listing, got {resumed}"
    );
    assert!(
        resumed.pointer("/nextToken").is_none(),
        "case {case:?}: the last page carries no token, got {resumed}"
    );

    // And a value the listing never handed out is refused with the error type alone.
    let unissued = [
        // A token-shaped value: base64 text, as a client that kept one across runs
        // would replay.
        "c2ltdWxhdGVkLWJyYW5jaC10b2tlbg==".to_string(),
        "not-a-token".to_string(),
        // A position past the end of this set, which is no position it would issue.
        (names.len() + 1).to_string(),
        "-1".to_string(),
        String::new(),
    ];
    for token in unissued {
        let (code, message) = error_with_message(
            &router,
            "ListBranches",
            &json!({ "repositoryName": repository, "nextToken": token }),
            CLIENT_ERROR_STATUS,
        )
        .await;
        assert_eq!(
            code, "InvalidContinuationTokenException",
            "case ({case}, {token:?}): expected code InvalidContinuationTokenException, \
             got {code:?}"
        );
        assert_eq!(
            message, "",
            "case ({case}, {token:?}): the class carries no message, got {message:?}"
        );
    }
}
