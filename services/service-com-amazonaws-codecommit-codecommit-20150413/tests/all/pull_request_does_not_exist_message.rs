// SPDX-License-Identifier: CC0-1.0

//! How CodeCommit words the refusal of a pull request id that IS an id and simply
//! names no pull request, over the wire: awsJson1_1 requests through the router that
//! serves the real emulator (the wire harness comes from the `repository_lifecycle`
//! suite, the pull request fixture and the operation list from the sibling
//! `pull_request_identifier_refusals` suite, rather than a second copy of either).
//!
//! The rule under test: an operation that takes a `pullRequestId` holding an id no
//! pull request answers to is refused with `PullRequestDoesNotExistException`
//! (`errorKind: client`, `httpError: 400` defaulted, a single `message` member —
//! `smithy_query(query="shape",shape="PullRequestDoesNotExistException")`), and WHICH
//! text that error carries turns on whether the account ever minted the id:
//!
//! * an id nothing was ever minted as — the service holds no record of it — is refused
//!   with the fixed sentences that name nothing of the request at all, neither the id
//!   nor the repository the call was scoped to;
//! * an id the account DID mint and can no longer serve — its repository was deleted,
//!   so the pull request went with it — is refused with the wording that names that
//!   id, because the service still knows the id was one of its own, EXCEPT by the
//!   operation that moves a pull request's status, which words that arm with nothing
//!   at all: its refusal carries the code and no `message` member. Which text this
//!   code carries is the refusing operation's own, not one wording the whole service
//!   shares.
//!
//! The tables span what that rule generalises over rather than one recorded call:
//! the operation reading the member — every implemented one, reporting and mutating
//! alike — the magnitude and spelling of the id nothing was minted as (the id just
//! past the minted one, a single digit, a nine-digit id, each side of the 32-bit
//! range, the largest id that fits in 64 bits, and a leading-zero spelling), the
//! repository the call is scoped to (two differently shaped names), and, for the
//! second arm, ids that WERE minted and whose repository is gone — asked both of the
//! operations that carry nothing but the id and of the ones that also carry a
//! `repositoryName` the account still holds — with the message compared byte for byte
//! on every row.
//!
//! Neighbouring suites own the neighbouring rules: `pull_request_identifier_refusals`
//! pins what a carried value that is not an id at all is refused with, and
//! `pull_request_lookup_precedence` pins which refusal a request that fails in more
//! than one way gets.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{error_with_message, withdrawn_pull_request, PULL_REQUEST_DOES_NOT_EXIST};

use crate::pull_request_comments::pull_request_on;
use crate::pull_request_identifier_refusals::{fixture_on, Fixture, PULL_REQUEST_ID_OPERATIONS};
use crate::repository_lifecycle::{emulator, ok, string_at};

/// The status the modelled error carries.
const CLIENT_ERROR_STATUS: u16 = 400;

/// The operation that moves a pull request's status — the one that words a withdrawn
/// id with nothing.
const STATUS_UPDATE: &str = "UpdatePullRequestStatus";

/// A refusal carrying no `message` member at all, which [`error_with_message`] reads
/// off such a body as the empty string.
const NO_MESSAGE: &str = "";

/// Whether this account ever minted the id a row names: what the wording turns on.
#[derive(Clone, Copy, Debug)]
enum Provenance {
    /// An id a pull request WAS minted as, whose repository was deleted, so the store
    /// can no longer serve it.
    Withdrawn,
    /// An id nothing was ever minted as, which the service holds no record of.
    Unminted,
}

/// The message `operation` carries refusing `pull_request_id`, given that id's
/// provenance: the fixed sentences for an id the service has no record of, and for one
/// it minted and can no longer serve the wording naming that id — except from the
/// status update, which words that arm with nothing.
fn expected_message(
    operation: &str,
    pull_request_id: &str,
    provenance: Provenance,
) -> String {
    match provenance {
        Provenance::Unminted => PULL_REQUEST_DOES_NOT_EXIST.to_string(),
        Provenance::Withdrawn if operation == STATUS_UPDATE => NO_MESSAGE.to_string(),
        Provenance::Withdrawn => withdrawn_pull_request(pull_request_id),
    }
}

/// The repository the first table's pull request lives in.
const REPOSITORY: &str = "pull-request-does-not-exist";

/// Two repositories whose names differ in shape and length — a CodeCommit
/// repository name is 1..100 characters of `[\w\.-]+`
/// (`smithy_query(query="shape",shape="RepositoryName")`) — so the second table can
/// show the refusal's wording owes nothing to the repository the call named. Neither
/// name is a run of letters the fixed sentence itself contains, so the row can also
/// ask whether the name was spliced into the message.
const REPOSITORIES: &[&str] = &["q7", "pull.request_does-not.exist-in-this-longer-repository"];

/// The operations whose request also carries a `repositoryName`, together with the
/// pull-request-scoped reads the message was reported wrong on: the rows of the
/// repository table.
const REPOSITORY_SCOPED_OPERATIONS: &[&str] = &[
    "GetPullRequest",
    "GetPullRequestOverrideState",
    "EvaluatePullRequestApprovalRules",
    "UpdatePullRequestApprovalState",
    "OverridePullRequestApprovalRules",
    "GetCommentsForPullRequest",
    "PostCommentForPullRequest",
    "MergePullRequestByFastForward",
    "MergePullRequestBySquash",
    "MergePullRequestByThreeWay",
];

/// Ids nothing was minted as, for a fixture whose own pull request is `minted`.
///
/// Rows differ along magnitude and spelling: the id immediately past the minted one,
/// a single digit, a nine-digit id, each side of the 32-bit range, the largest id that
/// fits in 64 bits, and a leading-zero spelling of an id that does not exist either.
fn unminted_ids(minted: &str) -> Vec<String> {
    let next = minted
        .parse::<u64>()
        .unwrap_or_else(|_| panic!("the minted pull request id {minted:?} is not a decimal id"))
        + 1;
    let ids = vec![
        next.to_string(),
        "9".to_string(),
        "999999999".to_string(),
        u64::from(u32::MAX).to_string(),
        (u64::from(u32::MAX) + 1).to_string(),
        u64::MAX.to_string(),
        "0000000009".to_string(),
    ];
    for id in &ids {
        assert_ne!(
            id, minted,
            "case {id:?}: a row must name an id that was not minted, and this one is the \
             fixture's own"
        );
    }
    ids
}

/// The stored pull request, as `GetPullRequest` projects it — what a refused call
/// must leave exactly as it found it.
async fn stored(router: &MultiServiceRouter, pull_request_id: &str) -> Value {
    ok(
        router,
        "GetPullRequest",
        &json!({ "pullRequestId": pull_request_id }),
    )
    .await
}

/// The refusal of one call that names `pull_request_id`, asserted down to the
/// message bytes against `expected`, and answered back so a caller can compare rows
/// with each other.
async fn refusal(
    fixture: &Fixture,
    operation: &str,
    pull_request_id: &str,
    expected: &str,
) -> String {
    let case = format!("{operation} / {pull_request_id:?} / {}", fixture.pr.repository);
    let mut body = fixture.request(operation);
    body["pullRequestId"] = json!(pull_request_id);

    let (code, message) =
        error_with_message(&fixture.router, operation, &body, CLIENT_ERROR_STATUS).await;
    assert_eq!(
        code, "PullRequestDoesNotExistException",
        "case {case:?}: expected PullRequestDoesNotExistException, got {code:?} saying {message:?}"
    );
    assert_eq!(
        message, expected,
        "case {case:?}: expected the message CodeCommit words that code with, got {message:?}"
    );
    message
}

#[tokio::test]
async fn every_operation_words_an_unminted_pull_request_id_with_the_same_fixed_text() {
    let fixture = fixture_on(REPOSITORY).await;
    let before = stored(&fixture.router, &fixture.pr.pull_request_id).await;

    for operation in PULL_REQUEST_ID_OPERATIONS {
        for pull_request_id in unminted_ids(&fixture.pr.pull_request_id) {
            let message = refusal(
                &fixture,
                operation,
                &pull_request_id,
                PULL_REQUEST_DOES_NOT_EXIST,
            )
            .await;
            // The same assertion stated as the property the text has to hold: an id
            // the service has no record of leaves it nothing of the request to name.
            assert!(
                !message.contains(&pull_request_id),
                "case {operation} / {pull_request_id:?}: the message names an id the service \
                 never minted, got {message:?}"
            );
            assert!(
                !message.contains(&fixture.pr.repository),
                "case {operation} / {pull_request_id:?}: the message names the repository, got \
                 {message:?}"
            );
        }
    }

    // None of those calls — the mutating ones included — changed what the next
    // caller sees.
    let after = stored(&fixture.router, &fixture.pr.pull_request_id).await;
    assert_eq!(
        after, before,
        "a refused id leaves the pull request unchanged, got {after}"
    );
}

#[tokio::test]
async fn the_wording_owes_nothing_to_the_repository_the_call_was_scoped_to() {
    let mut messages: BTreeSet<String> = BTreeSet::new();

    for repository in REPOSITORIES {
        let fixture = fixture_on(repository).await;
        let before = stored(&fixture.router, &fixture.pr.pull_request_id).await;

        for operation in REPOSITORY_SCOPED_OPERATIONS {
            for pull_request_id in unminted_ids(&fixture.pr.pull_request_id) {
                messages.insert(
                    refusal(
                        &fixture,
                        operation,
                        &pull_request_id,
                        PULL_REQUEST_DOES_NOT_EXIST,
                    )
                    .await,
                );
            }
        }

        let after = stored(&fixture.router, &fixture.pr.pull_request_id).await;
        assert_eq!(
            after, before,
            "case {repository:?}: a refused id leaves the pull request unchanged, got {after}"
        );
    }

    // Every row of both repositories words the refusal the same way: ONE message over
    // every id asked for and every repository the call was scoped to, so neither
    // reaches the wording.
    let expected: BTreeSet<String> = [PULL_REQUEST_DOES_NOT_EXIST.to_string()]
        .into_iter()
        .collect();
    assert_eq!(
        messages, expected,
        "every repository, operation and id words the refusal identically, got {messages:?}"
    );
}

/// The other arm of the rule: an id the account DID mint and can no longer serve.
///
/// Deleting a repository takes its pull requests with it, so the ids it minted name no
/// pull request afterwards — but the account minted them, and the refusal says so by
/// naming the id. The same store still holds a second repository's pull request, so
/// the ids one past the minted ones are the unminted arm, and the two wordings are
/// compared against each other on one emulator.
#[tokio::test]
async fn a_minted_id_whose_repository_was_deleted_is_worded_with_the_id_it_names() {
    let router = emulator();

    // Two repositories that go away, so the withdrawn rows differ along the id, and one
    // that stays, so a minted id the store can still serve is answered rather than
    // refused.
    let first = pull_request_on(&router, "pull-request-withdrawn-first").await;
    let second = pull_request_on(&router, "pull.request_withdrawn-second").await;
    let kept = pull_request_on(&router, "pull-request-kept").await;

    for repository in [&first.repository, &second.repository] {
        ok(
            &router,
            "DeleteRepository",
            &json!({ "repositoryName": repository }),
        )
        .await;
    }

    // The pull request on the repository that stayed is still served, so the store did
    // not simply forget everything.
    stored(&router, &kept.pull_request_id).await;

    let highest: u64 = kept
        .pull_request_id
        .parse()
        .unwrap_or_else(|_| panic!("a minted id is decimal, got {:?}", kept.pull_request_id));
    let rows: Vec<(&str, String, Provenance)> = vec![
        (
            "the id the first deleted repository minted",
            first.pull_request_id.clone(),
            Provenance::Withdrawn,
        ),
        (
            "the id the second deleted repository minted",
            second.pull_request_id.clone(),
            Provenance::Withdrawn,
        ),
        (
            "an id past every one this account minted",
            (highest + 1).to_string(),
            Provenance::Unminted,
        ),
        (
            "a nine-digit id this account never minted",
            "999999999".to_string(),
            Provenance::Unminted,
        ),
    ];

    // The reads and writes whose precedence resolves the pull request first, so the row
    // reaches the wording under test rather than the repository refusal that
    // `pull_request_lookup_precedence` owns.
    let operations = [
        "GetPullRequest",
        "DescribePullRequestEvents",
        "GetPullRequestApprovalStates",
        "GetPullRequestOverrideState",
        "UpdatePullRequestTitle",
        "UpdatePullRequestDescription",
        "UpdatePullRequestStatus",
        "CreatePullRequestApprovalRule",
        "UpdatePullRequestApprovalRuleContent",
    ];
    for (case, pull_request_id, provenance) in rows {
        for operation in operations {
            let expected = expected_message(operation, &pull_request_id, provenance);
            let body = request_for(operation, &pull_request_id);
            let (code, message) =
                error_with_message(&router, operation, &body, CLIENT_ERROR_STATUS).await;
            assert_eq!(
                code, "PullRequestDoesNotExistException",
                "case ({case}, {operation}): expected PullRequestDoesNotExistException, got \
                 {code:?} saying {message:?}"
            );
            assert_eq!(
                message, expected,
                "case ({case}, {operation}): expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// The per-operation half of that second arm: the status update words a withdrawn id
/// with NOTHING, where the operations that would have reported the pull request name
/// it.
///
/// Rows differ along the id's provenance — two ids the account minted whose
/// repositories were deleted, and three it never minted, spanning the id past the last
/// minted one, a nine-digit id and the largest id that fits in 64 bits — and, for the
/// status update, along the status the call asks for, since `PullRequestStatusEnum`
/// admits OPEN and CLOSED
/// (`smithy_query(query="shape",shape="PullRequestStatusEnum")`) and the pull-request
/// lookup is what fails before either is read. The reads on the same rows are the
/// contrast that keeps the rule from reading as "this emulator drops messages".
#[tokio::test]
async fn the_status_update_words_a_withdrawn_id_with_nothing_where_the_reads_name_it() {
    let router = emulator();
    let first = pull_request_on(&router, "status-update-withdrawn-first").await;
    let second = pull_request_on(&router, "status.update_withdrawn-second").await;
    // The pull request whose repository stays, so the store can be shown still to
    // serve a minted id after the refusals.
    let kept = pull_request_on(&router, "status-update-kept").await;

    for repository in [&first.repository, &second.repository] {
        ok(
            &router,
            "DeleteRepository",
            &json!({ "repositoryName": repository }),
        )
        .await;
    }
    let before = stored(&router, &kept.pull_request_id).await;

    let highest: u64 = kept
        .pull_request_id
        .parse()
        .unwrap_or_else(|_| panic!("a minted id is decimal, got {:?}", kept.pull_request_id));
    let rows: Vec<(&str, String, Provenance)> = vec![
        (
            "the id the first deleted repository minted",
            first.pull_request_id.clone(),
            Provenance::Withdrawn,
        ),
        (
            "the id the second deleted repository minted",
            second.pull_request_id.clone(),
            Provenance::Withdrawn,
        ),
        (
            "an id past every one this account minted",
            (highest + 1).to_string(),
            Provenance::Unminted,
        ),
        (
            "a nine-digit id this account never minted",
            "999999999".to_string(),
            Provenance::Unminted,
        ),
        (
            "the largest id that fits in 64 bits",
            u64::MAX.to_string(),
            Provenance::Unminted,
        ),
    ];

    for (case, pull_request_id, provenance) in &rows {
        for status in ["CLOSED", "OPEN"] {
            let case = format!("({case}, {status})");
            let expected = expected_message(STATUS_UPDATE, pull_request_id, *provenance);
            let (code, message) = error_with_message(
                &router,
                STATUS_UPDATE,
                &json!({ "pullRequestId": pull_request_id, "pullRequestStatus": status }),
                CLIENT_ERROR_STATUS,
            )
            .await;
            assert_eq!(
                code, "PullRequestDoesNotExistException",
                "case {case}: expected PullRequestDoesNotExistException, got {code:?} saying \
                 {message:?}"
            );
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
            if matches!(provenance, Provenance::Withdrawn) {
                // The same assertion as the property it states: the status update's
                // refusal of an id the store can no longer serve carries no words at
                // all, so in particular it names neither the id nor a repository.
                assert!(
                    message.is_empty(),
                    "case {case}: the status update words a withdrawn id with no message, got \
                     {message:?}"
                );
            }
        }
    }

    // The contrast on the very same rows: the operations that would have reported the
    // pull request DO word a withdrawn id, and name it.
    for (case, pull_request_id, provenance) in &rows {
        for operation in ["GetPullRequest", "DescribePullRequestEvents"] {
            let case = format!("({case}, {operation})");
            let expected = expected_message(operation, pull_request_id, *provenance);
            let body = request_for(operation, pull_request_id);
            let (code, message) =
                error_with_message(&router, operation, &body, CLIENT_ERROR_STATUS).await;
            assert_eq!(
                code, "PullRequestDoesNotExistException",
                "case {case}: expected PullRequestDoesNotExistException, got {code:?} saying \
                 {message:?}"
            );
            assert_eq!(
                message, expected,
                "case {case}: expected {expected:?}, got {message:?}"
            );
            assert!(
                !message.is_empty(),
                "case {case}: a read words this refusal, got {message:?}"
            );
        }
    }

    // None of those calls changed what the next caller sees of the pull request the
    // store still holds.
    let after = stored(&router, &kept.pull_request_id).await;
    assert_eq!(
        after, before,
        "a refused id leaves the pull request unchanged, got {after}"
    );
}

/// The repository-scoped half of that second arm: the operations that carry a
/// `repositoryName` as well as the id — the merge strategies and the pull request's
/// comments among them — asked for an id the account MINTED and can no longer serve,
/// while naming a repository it still holds.
///
/// These operations resolve a repository too, so a row has to name one that is there
/// for the call to reach the pull-request lookup at all; the id whose repository was
/// deleted therefore arrives beside a DIFFERENT, live repository. The wording still
/// turns on the id's provenance alone — neither the repository the call named nor the
/// operation that read the member reaches it — which is the same rule the two tables
/// above pin for an id nothing was minted as.
#[tokio::test]
async fn a_repository_scoped_call_words_a_withdrawn_id_by_the_id_it_names() {
    let router = emulator();
    // The pull request whose repository goes away, and the one whose repository stays:
    // every row below names the repository that stays, so the call gets past the
    // repository lookup and reaches the id.
    let withdrawn = pull_request_on(&router, "pull-request-withdrawn-scope").await;
    let host = pull_request_on(&router, "pull.request_host-repository").await;
    ok(
        &router,
        "DeleteRepository",
        &json!({ "repositoryName": withdrawn.repository }),
    )
    .await;

    // The live pull request answers the members a row needs beside the id, so the
    // fixture the two tables above drive is rebuilt here around it on this one
    // emulator rather than on a second one that never minted the withdrawn id.
    let read = stored(&router, &host.pull_request_id).await;
    let revision = string_at(&read, "/pullRequest/revisionId");
    let highest: u64 = host
        .pull_request_id
        .parse()
        .unwrap_or_else(|_| panic!("a minted id is decimal, got {:?}", host.pull_request_id));
    let fixture = Fixture {
        router,
        pr: host,
        revision,
    };
    let before = stored(&fixture.router, &fixture.pr.pull_request_id).await;

    // Rows differ along the id's provenance: one the account minted and cannot serve,
    // then ones it never minted, spanning the id past the last minted one, a
    // nine-digit id and the largest id that fits in 64 bits.
    let rows: Vec<(&str, String, String)> = vec![
        (
            "the id the deleted repository minted",
            withdrawn.pull_request_id.clone(),
            withdrawn_pull_request(&withdrawn.pull_request_id),
        ),
        (
            "an id past every one this account minted",
            (highest + 1).to_string(),
            PULL_REQUEST_DOES_NOT_EXIST.to_string(),
        ),
        (
            "a nine-digit id this account never minted",
            "999999999".to_string(),
            PULL_REQUEST_DOES_NOT_EXIST.to_string(),
        ),
        (
            "the largest id that fits in 64 bits",
            u64::MAX.to_string(),
            PULL_REQUEST_DOES_NOT_EXIST.to_string(),
        ),
    ];

    for (case, pull_request_id, expected) in rows {
        for operation in REPOSITORY_SCOPED_OPERATIONS {
            let message = refusal(&fixture, operation, &pull_request_id, &expected).await;
            assert!(
                !message.contains(&fixture.pr.repository),
                "case ({case}, {operation}): the message names the repository the call was \
                 scoped to, got {message:?}"
            );
        }
    }

    // None of those calls — the merges and the comment post included — changed what the
    // next caller sees of the pull request they named a repository of.
    let after = stored(&fixture.router, &fixture.pr.pull_request_id).await;
    assert_eq!(
        after, before,
        "a refused id leaves the pull request unchanged, got {after}"
    );
}

/// A request for `operation` naming `pull_request_id` and nothing the repository has
/// to hold, so the row reaches the pull-request lookup.
fn request_for(operation: &str, pull_request_id: &str) -> Value {
    match operation {
        "GetPullRequest" | "DescribePullRequestEvents" => {
            json!({ "pullRequestId": pull_request_id })
        }
        "GetPullRequestApprovalStates" | "GetPullRequestOverrideState" => json!({
            "pullRequestId": pull_request_id,
            "revisionId": "0".repeat(64),
        }),
        "UpdatePullRequestTitle" => json!({
            "pullRequestId": pull_request_id,
            "title": "a new title",
        }),
        "UpdatePullRequestDescription" => json!({
            "pullRequestId": pull_request_id,
            "description": "a new description",
        }),
        "UpdatePullRequestStatus" => json!({
            "pullRequestId": pull_request_id,
            "pullRequestStatus": "CLOSED",
        }),
        "CreatePullRequestApprovalRule" => json!({
            "pullRequestId": pull_request_id,
            "approvalRuleName": "a-rule",
            "approvalRuleContent":
                r#"{"Version":"2018-11-08","Statements":[{"Type":"Approvers","NumberOfApprovalsNeeded":1}]}"#,
        }),
        "UpdatePullRequestApprovalRuleContent" => json!({
            "pullRequestId": pull_request_id,
            "approvalRuleName": "a-rule",
            "newRuleContent":
                r#"{"Version":"2018-11-08","Statements":[{"Type":"Approvers","NumberOfApprovalsNeeded":2}]}"#,
        }),
        other => panic!("the suite drives no request for {other}"),
    }
}
