// SPDX-License-Identifier: CC0-1.0

//! The two reads that filter by an IDENTITY the caller names, over the wire:
//! `DescribePullRequestEvents`' `actorArn` and `ListPullRequests`' `authorArn`, driven
//! as awsJson1_1 requests through the router that serves the real emulator.
//!
//! The rule under test: a read narrowed by an identity resolves that identity against
//! the account's IAM records before it filters anything, so an ARN naming an entity
//! the account holds is served — with whatever rows name it, which may be none — and
//! one naming an entity of this account that IAM holds no record of is refused with
//! the operation's own `…DoesNotExistException` (`ActorDoesNotExistException` /
//! `AuthorDoesNotExistException`, `errorKind client`, `httpError 400`;
//! `smithy_query(query="operation",operation="DescribePullRequestEvents,ListPullRequests")`),
//! whose message names the identity the request asked for. That is what makes "this
//! identity did nothing" (an empty result) distinguishable from "there is no such
//! identity" (a typed refusal).
//!
//! The table spans what the rule generalises over rather than one recorded request:
//! the KIND of IAM entity the ARN names (user, role, assumed-role session), whether
//! the account holds it, whether the identity actually acted, the case of the entity
//! name (IAM entity names "are not distinguished by case"), and a near miss of a name
//! the account does hold. Both operations are asked every row, because the rule is
//! one rule answered by two codes.

use serde_json::{json, Value};

use service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;
use service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts;

use crate::harness::error_with_message;
use crate::repository_lifecycle::{base64, string_at};
use crate::wire::{caller_arn, emulator_with_callers, ok_as};

/// The status both refusals model (`errorKind: client`, `httpError: 400`, defaulted).
const CLIENT_ERROR_STATUS: u16 = 400;

/// The principals this suite calls as: the one that creates everything, and one the
/// account holds a key for that changes nothing at all.
const AUTHOR: &str = "AKIDPRAUTHOR";
const QUIET: &str = "AKIDQUIETCALLER";

/// The IAM role the account holds, for the rows naming a role and a session of one.
const HELD_ROLE: &str = "Reviewers";
/// The session name an assumed-role session ARN carries.
const SESSION: &str = "a-review-session";

const REPOSITORY: &str = "identity-filtered-reads";
const DESTINATION: &str = "main";
const SOURCE: &str = "feature";

/// One row: the ARN a read is narrowed by, and whether the account holds the identity
/// it names.
struct Row {
    case: &'static str,
    arn: String,
    held: bool,
}

/// The ARN of an IAM user of this account under the account root.
fn user_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:user/{name}", engine::emulator_account_id())
}

/// The ARN of an IAM role of this account under the account root.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// The ARN `sts:AssumeRole` reports for a session of the role `name`.
fn session_arn(name: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{name}/{SESSION}",
        engine::emulator_account_id()
    )
}

/// Record "the account holds the role `HELD_ROLE`" — the record `iam:CreateRole`
/// writes — so the rows naming that role and a session of it name an entity IAM can be
/// asked about.
fn hold_role(engine: &engine::InMemoryEngine) {
    let arn = role_arn(HELD_ROLE);
    let state = iam::service_state(engine).expect("the in-memory engine carries the IAM store");
    let mut store = state.lock();
    store.roles.insert(
        iam::name_key(HELD_ROLE),
        Role {
            path: "/".to_string(),
            role_name: HELD_ROLE.to_string(),
            role_id: sts::role_id(&arn),
            arn,
            create_date: ::aws_smithy_types::DateTime::from_secs(0),
            assume_role_policy_document: None,
            description: None,
            max_session_duration: Some(3_600),
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            source_role_template: None,
        },
    );
}

/// An emulator holding one repository with two diverged branches and one open pull
/// request, every change made by [`AUTHOR`].
struct Fixture {
    router: smithy_server_runtime::MultiServiceRouter,
    pull_request_id: String,
}

async fn fixture() -> Fixture {
    let (router, engine) = emulator_with_callers(&[AUTHOR, QUIET]);
    hold_role(&engine);
    ok_as(
        &router,
        AUTHOR,
        "CreateRepository",
        &json!({ "repositoryName": REPOSITORY }),
    )
    .await;
    let base = ok_as(
        &router,
        AUTHOR,
        "PutFile",
        &json!({
            "repositoryName": REPOSITORY,
            "branchName": DESTINATION,
            "filePath": "README.md",
            "fileContent": base64(b"alpha\n"),
            "commitMessage": "the destination version",
        }),
    )
    .await;
    let base = string_at(&base, "/commitId");
    ok_as(
        &router,
        AUTHOR,
        "CreateBranch",
        &json!({
            "repositoryName": REPOSITORY,
            "branchName": SOURCE,
            "commitId": base,
        }),
    )
    .await;
    ok_as(
        &router,
        AUTHOR,
        "PutFile",
        &json!({
            "repositoryName": REPOSITORY,
            "branchName": SOURCE,
            "filePath": "README.md",
            "fileContent": base64(b"alpha\nbeta\n"),
            "parentCommitId": base,
            "commitMessage": "the source version",
        }),
    )
    .await;
    let created = ok_as(
        &router,
        AUTHOR,
        "CreatePullRequest",
        &json!({
            "title": "a change to review",
            "targets": [{
                "repositoryName": REPOSITORY,
                "sourceReference": SOURCE,
                "destinationReference": DESTINATION,
            }],
            "clientRequestToken": "identity-filtered-reads-token",
        }),
    )
    .await;
    let pull_request_id = string_at(&created, "/pullRequest/pullRequestId");
    Fixture {
        router,
        pull_request_id,
    }
}

/// The rows: which identity each read is narrowed by.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an IAM user the account holds, which made every change",
            arn: caller_arn(AUTHOR),
            held: true,
        },
        Row {
            case: "an IAM user the account holds that changed nothing",
            arn: caller_arn(QUIET),
            held: true,
        },
        Row {
            case: "that same user named in another case, which IAM does not distinguish",
            arn: user_arn(&QUIET.to_ascii_lowercase()),
            held: true,
        },
        Row {
            case: "the user the emulator's own published credential speaks for",
            arn: ::service_common::caller_principal::ambient_user_arn(),
            held: true,
        },
        Row {
            case: "an IAM role the account holds",
            arn: role_arn(HELD_ROLE),
            held: true,
        },
        Row {
            case: "an assumed-role session of a role the account holds",
            arn: session_arn(HELD_ROLE),
            held: true,
        },
        Row {
            case: "an IAM user the account holds no record of",
            arn: user_arn("never-created"),
            held: false,
        },
        Row {
            case: "a near miss of a user name the account does hold",
            arn: format!("{}x", caller_arn(AUTHOR)),
            held: false,
        },
        Row {
            case: "an IAM role the account holds no record of",
            arn: role_arn("NeverCreated"),
            held: false,
        },
        Row {
            case: "an assumed-role session of a role the account holds no record of",
            arn: session_arn("NeverCreated"),
            held: false,
        },
    ]
}

#[tokio::test]
async fn an_event_read_narrowed_by_an_identity_resolves_it_before_it_filters() {
    let fixture = fixture().await;
    for row in rows() {
        let case = row.case;
        let body = json!({
            "pullRequestId": fixture.pull_request_id,
            "actorArn": row.arn,
        });
        if !row.held {
            let (code, message) = error_with_message(
                &fixture.router,
                "DescribePullRequestEvents",
                &body,
                CLIENT_ERROR_STATUS,
            )
            .await;
            assert_eq!(
                code, "ActorDoesNotExistException",
                "case {case:?}: expected ActorDoesNotExistException, got {code} saying {message:?}"
            );
            assert_eq!(
                message,
                format!(
                    "The pull request events could not be filtered because the specified user \
                     identity does not exist. Specified identity: {}. Verify that you provided a \
                     valid Amazon Resource Name (ARN) for this user, and then try again.",
                    row.arn
                ),
                "case {case:?}: expected the sentence that cause is worded with, got {message:?}"
            );
            continue;
        }
        let payload = ok_as(
            &fixture.router,
            AUTHOR,
            "DescribePullRequestEvents",
            &body,
        )
        .await;
        let events = payload
            .get("pullRequestEvents")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected pullRequestEvents in {payload}"));
        let made_the_changes = row.arn == caller_arn(AUTHOR);
        assert_eq!(
            !events.is_empty(),
            made_the_changes,
            "case {case:?}: expected the events that identity made ({} of them), got {payload}",
            if made_the_changes { "some" } else { "none" }
        );
        for event in events {
            assert_eq!(
                event.get("actorArn").and_then(Value::as_str),
                Some(row.arn.as_str()),
                "case {case:?}: every reported event is that identity's, got {event}"
            );
        }
    }
}

#[tokio::test]
async fn a_pull_request_listing_narrowed_by_an_identity_resolves_it_before_it_filters() {
    let fixture = fixture().await;
    for row in rows() {
        let case = row.case;
        let body = json!({
            "repositoryName": REPOSITORY,
            "authorArn": row.arn,
        });
        if !row.held {
            let (code, message) =
                error_with_message(&fixture.router, "ListPullRequests", &body, CLIENT_ERROR_STATUS)
                    .await;
            assert_eq!(
                code, "AuthorDoesNotExistException",
                "case {case:?}: expected AuthorDoesNotExistException, got {code} saying {message:?}"
            );
            assert_eq!(
                message,
                format!(
                    "The pull requests could not be filtered because the specified user identity \
                     does not exist. Specified identity: {}. Verify that you provided a valid \
                     Amazon Resource Name (ARN) for this user, and then try again.",
                    row.arn
                ),
                "case {case:?}: expected the sentence that cause is worded with, got {message:?}"
            );
            continue;
        }
        let payload = ok_as(&fixture.router, AUTHOR, "ListPullRequests", &body).await;
        let ids = payload
            .get("pullRequestIds")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected pullRequestIds in {payload}"));
        let created_it = row.arn == caller_arn(AUTHOR);
        let expected: Vec<&str> = if created_it {
            vec![fixture.pull_request_id.as_str()]
        } else {
            Vec::new()
        };
        let reported: Vec<&str> = ids.iter().filter_map(Value::as_str).collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the pull requests that identity created, got {payload}"
        );
    }
}

#[tokio::test]
async fn a_refused_identity_filter_changes_nothing_a_later_caller_sees() {
    let fixture = fixture().await;
    let unknown = user_arn("never-created");
    let whole = ok_as(
        &fixture.router,
        AUTHOR,
        "DescribePullRequestEvents",
        &json!({ "pullRequestId": fixture.pull_request_id }),
    )
    .await;

    for operation in ["DescribePullRequestEvents", "ListPullRequests"] {
        let body = match operation {
            "ListPullRequests" => json!({ "repositoryName": REPOSITORY, "authorArn": unknown }),
            _ => json!({ "pullRequestId": fixture.pull_request_id, "actorArn": unknown }),
        };
        error_with_message(&fixture.router, operation, &body, CLIENT_ERROR_STATUS).await;
    }

    let after = ok_as(
        &fixture.router,
        AUTHOR,
        "DescribePullRequestEvents",
        &json!({ "pullRequestId": fixture.pull_request_id }),
    )
    .await;
    assert_eq!(
        after, whole,
        "case {:?}: a refused filter records nothing, got {after}",
        "the log read after two refusals"
    );
}
