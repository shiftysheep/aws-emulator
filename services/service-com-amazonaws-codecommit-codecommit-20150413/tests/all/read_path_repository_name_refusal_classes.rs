// SPDX-License-Identifier: CC0-1.0

//! Which of `InvalidRepositoryNameException`'s sentences a READ earns for the
//! `repositoryName` it carried, over the wire — for the reads that address a
//! repository and report something held inside it.
//!
//! The rule under test: `RepositoryName` is `@length 1..100, pattern ^[\w\.-]+$`
//! (`smithy_query(query="operation",operation="GetRepository,GetBranch,GetCommit,GetDifferences,GetFile,GetFolder,GetRepositoryTriggers,GetCommentsForComparedCommit,GetCommentsForPullRequest")`
//! reports both on the member, and every operation below models
//! `InvalidRepositoryNameException` with `errorKind client`, `httpError 400`), and the
//! one code the service refuses a name with carries THREE texts whose leading sentence
//! is the only thing telling them apart — it is what lets a caller choose between
//! truncating the name and stripping characters from it:
//!
//! * a name every character of which the pattern admits, and which is longer than the
//!   modelled maximum, earns the sentence that names the LENGTH violation;
//! * a name outside the pattern earns the sentence that calls the name invalid;
//! * a name that is carried and holds no character at all earns the sentence that says
//!   the string was empty;
//! * a name AT the maximum is not refused for its length by any of these reads, which
//!   is what keeps the figure the sentences state honest: a repository so named is
//!   created, written to, branched and reviewed, and then read back through all nine.
//!
//! The sibling suites pin the same classes for the reads whose other `@required`
//! members are answered before dispatch (`repository_name_length_refusal_classes.rs`),
//! for the operations that MUTATE through a name
//! (`write_path_repository_name_refusal_classes.rs`), and for the ones that take the
//! name as their only addressing member, inside a pull request target or inside a
//! resource ARN (`repository_name_and_system_tag_message_text.rs`). This suite is the
//! READ face: each operation here reaches the name refusal on its own path — beside a
//! branch name, a commit id, a commit specifier and a file or folder path, a trigger
//! configuration, a compared commit, or a pull request id.
//!
//! The rows span what the rule generalises over: the operation, how far past the bound
//! the name is, which of the character classes the message names it combines, and the
//! way a name leaves the pattern.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{code_of, error_with_message};
use crate::pull_request_comments::{pull_request_on, PullRequest, PATH};
use crate::repository_lifecycle::{call, emulator, ok, string_at};
// The two name fixtures are the ones the sibling refusal suites build their rows from,
// so every face of the service is driven with the same names rather than another
// spelling of them.
use crate::repository_name_length_refusal_classes::{filler, mixed_name_of};

/// The HTTP status `InvalidRepositoryNameException` models (`errorKind: client`,
/// `httpError: 400`).
const CLIENT_ERROR_STATUS: u16 = 400;

/// `RepositoryName`'s modelled maximum length.
const NAME_MAX_LENGTH: usize = 100;

/// The three texts under test, written out here rather than read from the crate, so a
/// change to the crate's constants cannot change what this suite expects.
const REPOSITORY_NAME_TOO_LONG: &str =
    "The repository name exceeds the maximum number of allowed characters. Repository names can \
     be any valid combination of letters, numbers, periods, underscores, and dashes between 1 and \
     100 characters in length. Names are case sensitive. For more information, see Limits in the \
     AWS CodeCommit User Guide.";
const INVALID_REPOSITORY_NAME: &str =
    "The repository name is not valid. Repository names can be any valid combination of letters, \
     numbers, periods, underscores, and dashes between 1 and 100 characters in length. Names are \
     case sensitive. For more information, see Limits in the AWS CodeCommit User Guide.";
const EMPTY_REPOSITORY_NAME: &str =
    "A repository name is required, but the string is empty. Repository names can be any valid \
     combination of letters, numbers, periods, underscores, and dashes between 1 and 100 \
     characters in length. Names are case sensitive. For more information, see Limits in the AWS \
     CodeCommit User Guide.";

/// A well-formed git object name: 40 hexadecimal characters, so a row about the
/// repository name is not refused for the commit id it carried instead.
const WELL_FORMED_OBJECT_ID: &str = "0123456789abcdef0123456789abcdef01234567";

/// The branch every fixture repository's first commit lands on.
const DEFAULT_BRANCH: &str = "main";

/// A pull request id of the form `CreatePullRequest` mints, so a row about the
/// repository name is not refused for the pull request id it carried instead.
const WELL_FORMED_PULL_REQUEST_ID: &str = "1";

/// The nine READ operations that address a repository by a `repositoryName` member,
/// each carrying every other member the model requires, so the refusal under test is
/// the one about the name.
fn read_requests_naming(name: &str, ids: &RequestIds) -> Vec<(&'static str, Value)> {
    vec![
        ("GetRepository", json!({ "repositoryName": name })),
        (
            "GetBranch",
            json!({ "repositoryName": name, "branchName": DEFAULT_BRANCH }),
        ),
        (
            "GetCommit",
            json!({ "repositoryName": name, "commitId": ids.commit }),
        ),
        (
            "GetDifferences",
            json!({ "repositoryName": name, "afterCommitSpecifier": ids.commit }),
        ),
        (
            "GetFile",
            json!({
                "repositoryName": name,
                "commitSpecifier": ids.commit,
                "filePath": PATH,
            }),
        ),
        (
            // The root of the tree, which `GetFolder` names by the empty path.
            "GetFolder",
            json!({
                "repositoryName": name,
                "commitSpecifier": ids.commit,
                "folderPath": "",
            }),
        ),
        ("GetRepositoryTriggers", json!({ "repositoryName": name })),
        (
            "GetCommentsForComparedCommit",
            json!({ "repositoryName": name, "afterCommitId": ids.commit }),
        ),
        (
            "GetCommentsForPullRequest",
            json!({ "repositoryName": name, "pullRequestId": ids.pull_request }),
        ),
    ]
}

/// The ids the requests above carry beside the name: a commit of the repository and a
/// pull request against it, so every member but the name resolves to something.
struct RequestIds<'a> {
    commit: &'a str,
    pull_request: &'a str,
}

/// The ids to send when the request is expected to be refused for its NAME: well-formed
/// values naming nothing, because a request carrying a name the service will not accept
/// never reaches a repository to look them up in.
fn well_formed_ids() -> RequestIds<'static> {
    RequestIds {
        commit: WELL_FORMED_OBJECT_ID,
        pull_request: WELL_FORMED_PULL_REQUEST_ID,
    }
}

/// Drive every read with `name` and assert the code and the exact text, with nothing of
/// the request in it.
async fn assert_every_read_says(label: &str, name: &str, expected: &str) {
    let router = emulator();
    for (operation, body) in read_requests_naming(name, &well_formed_ids()) {
        let (code, message) =
            error_with_message(&router, operation, &body, CLIENT_ERROR_STATUS).await;
        assert_eq!(
            code, "InvalidRepositoryNameException",
            "case ({operation}, {label}): expected code InvalidRepositoryNameException, \
             got {code:?} saying {message:?}"
        );
        assert_eq!(
            message, expected,
            "case ({operation}, {label}): expected message {expected:?}, got {message:?}"
        );
        // The rejected value is the caller's; the text is the service's, so no part of
        // the request appears in it. (A name carrying no character is in every string,
        // so there is nothing to look for there.)
        assert!(
            name.is_empty() || !message.contains(name),
            "case ({operation}, {label}): the message must carry no value from the request, \
             got {message:?}"
        );
    }
}

/// A name every character of which the pattern admits, and which is longer than the
/// modelled maximum, earns the sentence that names the LENGTH violation — on every
/// operation that READS through a `repositoryName`.
///
/// The rows differ in how far past the bound the name is and in which of the character
/// classes the message names it combines, because neither changes the class of refusal.
#[tokio::test]
async fn a_name_past_the_modelled_maximum_states_the_length_rule() {
    let rows: Vec<(&str, String)> = vec![
        (
            "one character past the maximum",
            filler(NAME_MAX_LENGTH + 1),
        ),
        (
            "one character past the maximum, combining every class the message names",
            mixed_name_of(NAME_MAX_LENGTH + 1),
        ),
        ("far past the maximum", filler(NAME_MAX_LENGTH * 3)),
        (
            "far past the maximum, combining every class the message names",
            mixed_name_of(NAME_MAX_LENGTH * 7),
        ),
    ];

    for (label, name) in rows {
        assert_every_read_says(label, &name, REPOSITORY_NAME_TOO_LONG).await;
    }
}

/// A name whose characters the pattern does not admit keeps the other sentence — the
/// one that calls the name invalid — so the two classes stay apart on the read paths
/// too, and a caller can tell stripping characters from truncating.
///
/// The rows differ in the character that puts the name outside the pattern and in where
/// in the name it sits, none of which changes the class of refusal.
#[tokio::test]
async fn a_name_outside_the_character_set_keeps_the_character_set_sentence() {
    let rows: Vec<(&str, String)> = vec![
        ("a name holding a space", "not a name".to_string()),
        ("a name holding a slash", "team/repo".to_string()),
        ("a name holding a colon", "team:repo".to_string()),
        ("a name ending in an asterisk", "repo*".to_string()),
        ("a name opening with a quote", "\"repo".to_string()),
        (
            "a name at the maximum but for one character the pattern refuses",
            format!("{}!", filler(NAME_MAX_LENGTH - 1)),
        ),
    ];

    for (label, name) in rows {
        assert_every_read_says(label, &name, INVALID_REPOSITORY_NAME).await;
    }
}

/// A name the request DID carry and that holds no character is the member's other
/// length bound (`@length min 1`), and earns the third sentence — the one saying the
/// string was empty — rather than either sentence above, on the same reads.
#[tokio::test]
async fn a_name_that_holds_no_character_says_the_string_was_empty() {
    assert_every_read_says("a name carried as the empty string", "", EMPTY_REPOSITORY_NAME).await;
}

/// Every read of a repository whose name is AT the modelled maximum, each asserted on
/// what that read reports about the stored repository.
async fn assert_every_read_serves(label: &str, router: &MultiServiceRouter, pr: &PullRequest) {
    let name = pr.repository.as_str();

    let metadata = ok(router, "GetRepository", &json!({ "repositoryName": name })).await;
    assert_eq!(
        string_at(&metadata, "/repositoryMetadata/repositoryName"),
        name,
        "case {label:?}: GetRepository must report the stored name, got {metadata}"
    );

    let branch = ok(
        router,
        "GetBranch",
        &json!({ "repositoryName": name, "branchName": DEFAULT_BRANCH }),
    )
    .await;
    assert_eq!(
        string_at(&branch, "/branch/commitId"),
        pr.before_commit,
        "case {label:?}: GetBranch must report the stored tip, got {branch}"
    );

    let commit = ok(
        router,
        "GetCommit",
        &json!({ "repositoryName": name, "commitId": pr.after_commit }),
    )
    .await;
    assert_eq!(
        string_at(&commit, "/commit/commitId"),
        pr.after_commit,
        "case {label:?}: GetCommit must report the commit it was asked for, got {commit}"
    );

    let differences = ok(
        router,
        "GetDifferences",
        &json!({
            "repositoryName": name,
            "beforeCommitSpecifier": pr.before_commit,
            "afterCommitSpecifier": pr.after_commit,
        }),
    )
    .await;
    assert_eq!(
        differences
            .get("differences")
            .and_then(Value::as_array)
            .map(|rows| rows
                .iter()
                .filter_map(|row| row.pointer("/afterBlob/blobId").and_then(Value::as_str))
                .collect::<Vec<_>>()),
        Some(vec![pr.after_blob.as_str()]),
        "case {label:?}: GetDifferences must report the blob the source branch holds, \
         got {differences}"
    );

    let file = ok(
        router,
        "GetFile",
        &json!({
            "repositoryName": name,
            "commitSpecifier": pr.after_commit,
            "filePath": PATH,
        }),
    )
    .await;
    assert_eq!(
        string_at(&file, "/blobId"),
        pr.after_blob,
        "case {label:?}: GetFile must report the stored blob, got {file}"
    );

    let folder = ok(
        router,
        "GetFolder",
        &json!({
            "repositoryName": name,
            "commitSpecifier": pr.after_commit,
            "folderPath": "",
        }),
    )
    .await;
    assert_eq!(
        folder
            .get("files")
            .and_then(Value::as_array)
            .map(|files| files
                .iter()
                .filter_map(|entry| entry.get("absolutePath").and_then(Value::as_str))
                .collect::<Vec<_>>()),
        Some(vec![PATH]),
        "case {label:?}: GetFolder must list the stored file at the root, got {folder}"
    );

    let triggers = ok(
        router,
        "GetRepositoryTriggers",
        &json!({ "repositoryName": name }),
    )
    .await;
    assert_eq!(
        triggers.get("triggers"),
        Some(&json!([])),
        "case {label:?}: GetRepositoryTriggers must report the configuration of a \
         repository nobody has configured, got {triggers}"
    );

    let compared = ok(
        router,
        "GetCommentsForComparedCommit",
        &json!({
            "repositoryName": name,
            "beforeCommitId": pr.before_commit,
            "afterCommitId": pr.after_commit,
        }),
    )
    .await;
    assert_eq!(
        compared
            .get("commentsForComparedCommitData")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(0),
        "case {label:?}: GetCommentsForComparedCommit must report the comparison nobody \
         has commented on, got {compared}"
    );

    let on_pull_request = ok(
        router,
        "GetCommentsForPullRequest",
        &json!({
            "repositoryName": name,
            "pullRequestId": pr.pull_request_id,
            "beforeCommitId": pr.before_commit,
            "afterCommitId": pr.after_commit,
        }),
    )
    .await;
    assert_eq!(
        on_pull_request
            .get("commentsForPullRequestData")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(0),
        "case {label:?}: GetCommentsForPullRequest must report the pull request nobody \
         has commented on, got {on_pull_request}"
    );
}

/// The figure the sentences state is the one the service applies: a name AT the
/// modelled maximum is not refused for its length by any of these reads — a repository
/// so named is created, written to, branched and reviewed, and every one of the nine
/// reads serves it from what was stored.
#[tokio::test]
async fn a_name_at_the_modelled_maximum_is_served_by_every_read() {
    for (label, name) in [
        (
            "the maximum, in one repeated character",
            filler(NAME_MAX_LENGTH),
        ),
        (
            "the maximum, combining every class the message names",
            mixed_name_of(NAME_MAX_LENGTH),
        ),
    ] {
        assert_eq!(
            name.chars().count(),
            NAME_MAX_LENGTH,
            "case {label:?}: the fixture must build a name of exactly {NAME_MAX_LENGTH} \
             characters, got {}",
            name.chars().count()
        );
        let router = emulator();
        let pr = pull_request_on(&router, &name).await;
        assert_every_read_serves(label, &router, &pr).await;

        // And none of the nine refuses such a name as a name even when what it asks
        // for beside the name is not there: each is refused for what it could not
        // find instead.
        for (operation, body) in read_requests_naming(&name, &well_formed_ids()) {
            let (status, answered) = call(&router, operation, &body).await;
            if status == CLIENT_ERROR_STATUS {
                assert_ne!(
                    code_of(&answered),
                    "InvalidRepositoryNameException",
                    "case ({operation}, {label}): a name at the modelled maximum must not be \
                     refused as a name, got {answered}"
                );
            }
        }
    }
}
