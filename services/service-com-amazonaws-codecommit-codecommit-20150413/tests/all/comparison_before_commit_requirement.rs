// SPDX-License-Identifier: CC0-1.0

//! When a comparison may name only its AFTER side, over the wire:
//! `PostCommentForComparedCommit` and `GetCommentsForComparedCommit` driven as
//! awsJson1_1 requests through the router that serves the real emulator.
//!
//! The rule under test: on the compared-commit comment pair the before side of the
//! comparison may be omitted ONLY where the after side is an initial commit of the
//! repository — a commit its history starts from, with no parent — because a
//! comparison's before side is the version it starts from
//! (`PostCommentForComparedCommit`'s `beforeCommitId`: "Required for commenting on
//! any commit unless that commit is the initial commit",
//! `smithy_query(query="doc",shape="PostCommentForComparedCommitInput",member="beforeCommitId")`).
//! Any other after commit with no before side is refused with the
//! `InvalidCommitIdException` both operations model (`errorKind: client`,
//! `httpError: 400` —
//! `smithy_query(query="operation",operation="PostCommentForComparedCommit,GetCommentsForComparedCommit")`),
//! stating that commit id, and nothing is stored for the refused write.
//!
//! The table spans what the rule generalises over rather than one recorded request:
//! the length of the repository's history (one commit, two, four), which commit of it
//! the call names (the initial commit, the one after it, every later one up to the
//! tip), how the before side is left out (the member absent, or present and carrying
//! no character), and both operations of the pair. A named before side is the control
//! for every row: the same commits are served whenever the comparison names both of
//! its sides.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::error_with_message;
use crate::repository_lifecycle::{base64, emulator_with_engine, ok, string_at};
use crate::wire::fresh_client_request_token;

/// The file every commit of a chain writes, so each commit differs from the last.
const FILE_PATH: &str = "history.md";

/// The modelled error code a comparison with no admissible before side is refused
/// with.
const INVALID_COMMIT_ID: &str = "InvalidCommitIdException";

/// The HTTP status that refusal carries.
const CLIENT_ERROR_STATUS: u16 = 400;

/// What the refusal SAYS: the fixed text around the one variable part, the after
/// commit id as the request spelled it. Spelled out here rather than read from the
/// crate, so a change to the crate's own template cannot change what this suite
/// expects. The space before the colon is CodeCommit's own.
fn not_the_initial_commit(commit_id: &str) -> String {
    format!("Commit Id : {commit_id} is not the initial commit in the repository.")
}

/// A repository holding a chain of `length` commits on `main`, oldest first: the
/// first is the repository's initial commit (it has no parent), and every later one
/// names the commit before it as its parent.
async fn chain(router: &MultiServiceRouter, name: &str, length: usize) -> Vec<String> {
    ok(
        router,
        "CreateRepository",
        &json!({ "repositoryName": name }),
    )
    .await;
    let mut commits: Vec<String> = Vec::new();
    for revision in 0..length {
        let mut body = json!({
            "repositoryName": name,
            "branchName": "main",
            "filePath": FILE_PATH,
            "fileContent": base64(format!("revision {revision} of {name}\n").as_bytes()),
            "commitMessage": format!("revision {revision}"),
        });
        if let Some(parent) = commits.last() {
            body["parentCommitId"] = json!(parent);
        }
        let put = ok(router, "PutFile", &body).await;
        commits.push(string_at(&put, "/commitId"));
    }
    commits
}

/// How a row leaves the before side out.
#[derive(Debug, Clone, Copy)]
enum Omission {
    /// The member is not in the request at all.
    Absent,
    /// The member is there and carries no character, which names no commit and so
    /// is the same as leaving it out.
    Empty,
}

impl Omission {
    /// `body` with the before side left out this way.
    fn applied(self, mut body: Value) -> Value {
        if let Self::Empty = self {
            body["beforeCommitId"] = json!("");
        }
        body
    }
}

/// How many comments the repository holds, read out of the service's own state.
fn stored_comments(engine: &engine::InMemoryEngine, repository: &str) -> usize {
    use service_com_amazonaws_codecommit_codecommit_20150413::state::ComAmazonawsCodecommitCodecommit20150413State;

    engine
        .state::<ComAmazonawsCodecommitCodecommit20150413State>()
        .lock()
        .repositories
        .get(repository)
        .unwrap_or_else(|| panic!("no repository {repository:?} in the store"))
        .comments
        .len()
}

#[tokio::test]
async fn a_comparison_may_omit_its_before_side_only_on_the_initial_commit() {
    let (router, engine) = emulator_with_engine();

    // Histories of three lengths: the degenerate one where the only commit IS the
    // initial commit, a pair, and a longer chain whose middle commits are neither
    // the initial commit nor the tip.
    for length in [1usize, 2, 4] {
        let repository = format!("omitted-before-{length}");
        let commits = chain(&router, &repository, length).await;
        // One served write per accepted row, which is what the store must hold at
        // the end: every refused write stored nothing.
        let mut served_writes = 0usize;

        for (position, commit_id) in commits.iter().enumerate() {
            for omission in [Omission::Absent, Omission::Empty] {
                let case = format!(
                    "history of {length}, commit {position} of {length}, before side {omission:?}"
                );
                let read_body = omission.applied(json!({
                    "repositoryName": repository,
                    "afterCommitId": commit_id,
                }));
                let write_body = omission.applied(json!({
                    "repositoryName": repository,
                    "afterCommitId": commit_id,
                    "content": "a note on the comparison",
                    "clientRequestToken": fresh_client_request_token(),
                }));

                // The initial commit is the one after side a comparison needs no
                // before side for.
                if position == 0 {
                    let read = ok(&router, "GetCommentsForComparedCommit", &read_body).await;
                    assert!(
                        read.get("commentsForComparedCommitData")
                            .and_then(Value::as_array)
                            .is_some(),
                        "case {case:?}: expected the comparison to be read, got {read}"
                    );
                    let posted = ok(&router, "PostCommentForComparedCommit", &write_body).await;
                    served_writes += 1;
                    assert_eq!(
                        posted.get("afterCommitId").and_then(Value::as_str),
                        Some(commit_id.as_str()),
                        "case {case:?}: expected the comment filed on that commit, got {posted}"
                    );
                    assert_eq!(
                        posted.get("beforeCommitId"),
                        None,
                        "case {case:?}: a comparison with no before side reports none, got \
                         {posted}"
                    );
                    continue;
                }

                for (operation, body) in [
                    ("GetCommentsForComparedCommit", &read_body),
                    ("PostCommentForComparedCommit", &write_body),
                ] {
                    let (code, message) =
                        error_with_message(&router, operation, body, CLIENT_ERROR_STATUS).await;
                    assert_eq!(
                        code, INVALID_COMMIT_ID,
                        "case {case:?} on {operation}: expected {INVALID_COMMIT_ID}, got {code:?} \
                         saying {message:?}"
                    );
                    assert_eq!(
                        message,
                        not_the_initial_commit(commit_id),
                        "case {case:?} on {operation}: expected {:?}, got {message:?}",
                        not_the_initial_commit(commit_id)
                    );
                }
            }
        }

        assert_eq!(
            stored_comments(&engine, &repository),
            served_writes,
            "history of {length}: only the {served_writes} served writes may have stored a \
             comment, got {} in the store",
            stored_comments(&engine, &repository)
        );
    }
}

#[tokio::test]
async fn a_comparison_that_names_both_sides_is_served_on_every_commit_of_the_history() {
    // The control for the table above: the same commits that cannot be commented on
    // alone are served whenever the comparison names its before side, and the
    // comment is read back from the comparison it was filed under.
    let (router, _engine) = emulator_with_engine();
    let repository = "named-before".to_string();
    let commits = chain(&router, &repository, 4).await;

    for (position, commit_id) in commits.iter().enumerate().skip(1) {
        let case = format!("commit {position} against the commit before it");
        // The before side is the commit this one was built on, and — for the last
        // row — the repository's initial commit instead, so the pair spans more
        // than one step of the history.
        let before_commit_id = if position + 1 == commits.len() {
            &commits[0]
        } else {
            &commits[position - 1]
        };
        let posted = ok(
            &router,
            "PostCommentForComparedCommit",
            &json!({
                "repositoryName": repository,
                "beforeCommitId": before_commit_id,
                "afterCommitId": commit_id,
                "content": format!("a note on {case}"),
                "clientRequestToken": fresh_client_request_token(),
            }),
        )
        .await;
        let comment_id = string_at(&posted, "/comment/commentId");

        let read = ok(
            &router,
            "GetCommentsForComparedCommit",
            &json!({
                "repositoryName": repository,
                "beforeCommitId": before_commit_id,
                "afterCommitId": commit_id,
            }),
        )
        .await;
        let reported: Vec<String> = read
            .get("commentsForComparedCommitData")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no comparison data in {read}"))
            .iter()
            .filter_map(|entry| entry.get("comments").and_then(Value::as_array))
            .flatten()
            .map(|comment| string_at(comment, "/commentId"))
            .collect();
        assert_eq!(
            reported,
            vec![comment_id.clone()],
            "case {case:?}: expected the comparison to report the comment posted on it, got {read}"
        );
    }
}
