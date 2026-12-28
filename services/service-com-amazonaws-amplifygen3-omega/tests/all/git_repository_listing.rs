// SPDX-License-Identifier: CC0-1.0

//! Listing the repositories a connected Git provider account exposes, end to end over HTTP.
//!
//! Every case drives the real wire path — an `http::Request` through
//! [`MultiServiceRouter::dispatch`], over the one-service emulator the sibling suite
//! `git_repository_file_read` assembles, whose harness this suite shares — so the
//! `restJson1` protocol, the boundary constraint validation and the handler all run, and
//! every assertion is on the response BODY.
//!
//! The rules under test:
//!
//! * a listing reports the repositories the store holds for the provider and owner the
//!   request names, each as the account exposes it: the connection's provider and owner, the
//!   full path the provider addresses the repository by, the last segment of that path as
//!   the name, the repository's default branch, the instant it last changed when the store
//!   holds one, and the provider's HTTPS clone URL for it;
//! * the order is the provider's: GitLab's projects come "with the most recently active
//!   first", and GitHub's walk the one total order over their paths;
//! * a page carries at most `MaxResults` entries and a `NextToken` only while a repository
//!   is left past it, the token resumes the walk exactly where the page stopped, and a token
//!   issued for another account's listing is refused rather than resuming somewhere else;
//! * a provider and owner pair this account holds no connection to is the modelled
//!   `GitConnectionDisconnectedException` (HTTP 409);
//! * a listing is a read: it leaves the next caller seeing exactly what it saw, and what it
//!   reports is readable through `GetFile`, the sibling read of the same store.
//!
//! The rows differ along everything the rules generalise over: the provider (`GITHUB` and
//! `GITLAB`), the owner, the depth of the repository path (`my-org/my-app` and a GitLab
//! subgroup path), the default branch, whether the store holds a last-change instant, how
//! many repositories the account exposes, and the page size asked for.
//!
//! Sources for the values written by hand here:
//!
//! * `smithy_query(query="operation",operation="ListRepositories",model_path="services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json")`
//!   — the `GET /git-connections/repositories` route, its two required and two optional
//!   query parameters, and the two members of its response.
//! * `smithy_query(query="shape",shape="RepositorySummary",...)` — the seven members of one
//!   reported repository.
//! * `smithy_query(query="doc",shape="ListRepositories",...)` — the order GitLab's projects
//!   are reported in.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use service_com_amazonaws_amplifygen3_omega::state::{
    invalid_next_token_message, git_connection_disconnected_message,
    ComAmazonawsAmplifygen3OmegaState, GitConnection, GitRepository, DEFAULT_BRANCH_NAME,
};

use crate::git_repository_file_read::{
    percent_encoded, Emulator, FileRequest, Reply, GITHUB, GITLAB,
};

/// One repository seeded into a connected account, and what the listing must report for it.
struct SeededRepository {
    /// "The full path of the repository in the Git provider, for example my-org/my-app."
    repository_path: &'static str,
    /// The default branch the store holds for it, or `None` for a repository stored without
    /// one — reported as [`DEFAULT_BRANCH_NAME`].
    default_branch: Option<&'static str>,
    /// When it last changed in the provider, in milliseconds past the epoch, or `None` for a
    /// repository the store knows no last change for.
    updated_at_millis: Option<u64>,
}

impl SeededRepository {
    /// The name the listing reports: the last segment of the path.
    fn expected_name(&self) -> &'static str {
        self.repository_path
            .split('/')
            .next_back()
            .unwrap_or(self.repository_path)
    }

    /// The default branch the listing reports.
    fn expected_default_branch(&self) -> &'static str {
        self.default_branch.unwrap_or(DEFAULT_BRANCH_NAME)
    }
}

/// `millis` milliseconds past the epoch, as a fixed instant a case can expect back. Nothing
/// here reads the host clock, so the reported instants are the seeded ones.
fn at_millis(millis: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(millis)
}

/// Store `repositories` as the repositories `owner`'s account at `provider` exposes — the
/// state a Git authorization flow leaves behind and this listing answers from.
fn connect_repositories(
    emulator: &Emulator,
    provider: &str,
    owner: &str,
    repositories: &[SeededRepository],
) {
    let state = emulator
        .engine
        .state::<ComAmazonawsAmplifygen3OmegaState>();
    let mut store = state.lock();
    let connection = store
        .git_connections
        .entry((provider.to_string(), owner.to_string()))
        .or_insert_with(|| GitConnection::new(provider, owner));
    for seeded in repositories {
        let repository = connection
            .repositories
            .entry(seeded.repository_path.to_string())
            .or_insert_with(|| GitRepository::new(seeded.repository_path));
        if let Some(default_branch) = seeded.default_branch {
            repository.default_branch = default_branch.to_string();
        }
        repository.updated_at = seeded.updated_at_millis.map(at_millis);
    }
}

/// One `ListRepositories` call: `GET /git-connections/repositories` with the parameters it
/// binds to the query string, each percent-encoded as an SDK sends it.
async fn list_repositories(
    emulator: &Emulator,
    provider: &str,
    owner: &str,
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> Reply {
    let mut query = vec![
        format!("provider={}", percent_encoded(provider)),
        format!("owner={}", percent_encoded(owner)),
    ];
    if let Some(max_results) = max_results {
        query.push(format!("maxResults={max_results}"));
    }
    if let Some(next_token) = next_token {
        query.push(format!("nextToken={}", percent_encoded(next_token)));
    }
    emulator
        .send(
            "GET",
            &format!("/git-connections/repositories?{}", query.join("&")),
        )
        .await
}

/// The `Repositories` member of a successful listing.
fn reported(case: &str, reply: &Reply) -> Vec<Value> {
    reply
        .ok(case)
        .get("Repositories")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: expected a Repositories list in {:?}", reply.body))
        .clone()
}

/// The `RepositoryPath` of every entry of one page, in the order the page reported them.
fn reported_paths(case: &str, reply: &Reply) -> Vec<String> {
    reported(case, reply)
        .iter()
        .map(|entry| {
            entry
                .get("RepositoryPath")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?}: expected a RepositoryPath in {entry}"))
                .to_string()
        })
        .collect()
}

/// The `NextToken` a page carries, or `None` on a last page.
fn next_token(reply: &Reply) -> Option<String> {
    reply
        .body
        .get("NextToken")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The repositories of one GitHub organization, spanning a repository stored with its own
/// default branch, one stored without, and one the store knows no last change for.
fn github_repositories() -> Vec<SeededRepository> {
    vec![
        SeededRepository {
            repository_path: "an-org/an-app",
            default_branch: None,
            updated_at_millis: Some(1_735_689_600_000),
        },
        SeededRepository {
            repository_path: "an-org/another-app",
            default_branch: Some("release-2026"),
            updated_at_millis: Some(1_767_225_600_500),
        },
        SeededRepository {
            repository_path: "an-org/a-third-app",
            default_branch: Some("trunk"),
            updated_at_millis: None,
        },
    ]
}

/// The projects of one GitLab user, one of them under a subgroup.
fn gitlab_repositories() -> Vec<SeededRepository> {
    vec![
        SeededRepository {
            repository_path: "a-user/a-project",
            default_branch: None,
            updated_at_millis: Some(1_700_000_000_000),
        },
        SeededRepository {
            repository_path: "a-group/a-subgroup/an-app",
            default_branch: Some("develop"),
            updated_at_millis: Some(1_800_000_000_000),
        },
    ]
}

/// RULE: a listing reports every repository the named connected account exposes, each as the
/// account exposes it — the connection's provider and owner, the path, its last segment as
/// the name, the default branch, the stored last-change instant, and the provider's HTTPS
/// clone URL.
#[tokio::test]
async fn a_listing_reports_every_repository_of_the_connected_account() {
    let emulator = Emulator::new();
    connect_repositories(&emulator, GITHUB, "an-org", &github_repositories());
    connect_repositories(&emulator, GITLAB, "a-user", &gitlab_repositories());

    for (case, provider, owner, seeded, clone_host) in [
        (
            "a GitHub organization's repositories",
            GITHUB,
            "an-org",
            github_repositories(),
            "github.com",
        ),
        (
            "a GitLab user's projects",
            GITLAB,
            "a-user",
            gitlab_repositories(),
            "gitlab.com",
        ),
    ] {
        let reply = list_repositories(&emulator, provider, owner, None, None).await;
        let entries = reported(case, &reply);
        assert_eq!(
            entries.len(),
            seeded.len(),
            "case {case:?}: expected {} repositories, got {entries:?}",
            seeded.len()
        );
        assert_eq!(
            next_token(&reply),
            None,
            "case {case:?}: expected no NextToken on a listing that fits one page, got {:?}",
            reply.body
        );

        for expected in &seeded {
            let entry = entries
                .iter()
                .find(|entry| {
                    entry.get("RepositoryPath").and_then(Value::as_str)
                        == Some(expected.repository_path)
                })
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the repository {:?} in {entries:?}",
                        expected.repository_path
                    )
                });
            for (member, value) in [
                ("Provider", provider.to_string()),
                ("Owner", owner.to_string()),
                ("Name", expected.expected_name().to_string()),
                (
                    "DefaultBranch",
                    expected.expected_default_branch().to_string(),
                ),
                ("RepositoryPath", expected.repository_path.to_string()),
                (
                    // The provider's own HTTPS clone URL for the path.
                    "CloneUrl",
                    format!("https://{clone_host}/{}.git", expected.repository_path),
                ),
            ] {
                let actual = entry.get(member).and_then(Value::as_str);
                assert_eq!(
                    actual,
                    Some(value.as_str()),
                    "case {case:?} ({}): expected {member} {value:?}, got {actual:?}",
                    expected.repository_path
                );
            }

            let updated_at = entry.get("UpdatedAt").and_then(Value::as_f64);
            match expected.updated_at_millis {
                // `Timestamp` travels as epoch seconds with a fraction in restJson1.
                Some(millis) => {
                    let wanted = millis as f64 / 1_000.0;
                    assert_eq!(
                        updated_at,
                        Some(wanted),
                        "case {case:?} ({}): expected UpdatedAt {wanted}, got {updated_at:?}",
                        expected.repository_path
                    );
                }
                None => assert_eq!(
                    updated_at,
                    None,
                    "case {case:?} ({}): expected no UpdatedAt for a repository with no stored \
                     last change, got {updated_at:?}",
                    expected.repository_path
                ),
            }
        }
    }
}

/// RULE: a listing is a read — it leaves the next caller seeing exactly what it saw — and
/// what it reports is the same store `GetFile` reads, so a repository it reports is one a
/// file read of its default branch serves.
#[tokio::test]
async fn a_listing_changes_nothing_and_reports_what_the_file_read_serves() {
    let emulator = Emulator::new();
    connect_repositories(&emulator, GITHUB, "an-org", &github_repositories());
    emulator.connect(
        GITHUB,
        "an-org",
        "an-org/another-app",
        "release-2026",
        &[("package.json", b"{\n  \"name\": \"another-app\"\n}\n".to_vec())],
    );

    let first = list_repositories(&emulator, GITHUB, "an-org", None, None).await;
    let first_body = first.ok("the first listing").clone();
    let second = list_repositories(&emulator, GITHUB, "an-org", None, None).await;
    let second_body = second.ok("the second listing").clone();
    assert_eq!(
        first_body, second_body,
        "case \"two listings of one account\": expected the same page both times"
    );

    // The entry the listing reports addresses a repository the sibling read serves: its
    // path and its default branch are what `GetFile` is called with.
    let entry = reported("the first listing", &first)
        .into_iter()
        .find(|entry| {
            entry.get("RepositoryPath").and_then(Value::as_str) == Some("an-org/another-app")
        })
        .expect("case \"the reported repository\": expected the seeded repository");
    let repository_path = entry["RepositoryPath"].as_str().expect("a path").to_string();
    let default_branch = entry["DefaultBranch"]
        .as_str()
        .expect("a default branch")
        .to_string();
    let file = emulator
        .get_file(&FileRequest::new(
            GITHUB,
            "an-org",
            &repository_path,
            &default_branch,
            "package.json",
        ))
        .await;
    file.ok("a file read of the reported repository");
}

/// RULE: the order is the provider's — GitLab's projects with the most recently active
/// first, GitHub's in the one total order over their paths — and a repository the store
/// knows no last change for comes after those it does.
#[tokio::test]
async fn repositories_are_listed_in_the_order_the_provider_documents() {
    let emulator = Emulator::new();
    let paths = [
        ("an-org/a-app", Some(2_000)),
        ("an-org/b-app", Some(1_000)),
        ("an-org/c-app", Some(3_000)),
        ("an-org/d-app", None),
    ];
    for provider in [GITHUB, GITLAB] {
        let seeded: Vec<SeededRepository> = paths
            .iter()
            .map(|(repository_path, updated_at_millis)| SeededRepository {
                repository_path,
                default_branch: None,
                updated_at_millis: *updated_at_millis,
            })
            .collect();
        connect_repositories(&emulator, provider, "an-org", &seeded);
    }

    for (case, provider, expected) in [
        (
            "GitHub walks the paths in order",
            GITHUB,
            vec![
                "an-org/a-app",
                "an-org/b-app",
                "an-org/c-app",
                "an-org/d-app",
            ],
        ),
        (
            "GitLab reports the most recently active first",
            GITLAB,
            vec![
                "an-org/c-app",
                "an-org/a-app",
                "an-org/b-app",
                "an-org/d-app",
            ],
        ),
    ] {
        let reply = list_repositories(&emulator, provider, "an-org", None, None).await;
        let actual = reported_paths(case, &reply);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: a page carries at most `MaxResults` entries and a `NextToken` only while a
/// repository is left past it, and resuming with that token walks the rest of the listing
/// exactly once, in the same order, whatever page size was asked for.
#[tokio::test]
async fn a_page_is_bounded_by_max_results_and_its_token_resumes_the_walk() {
    let emulator = Emulator::new();
    connect_repositories(&emulator, GITHUB, "an-org", &github_repositories());
    connect_repositories(&emulator, GITLAB, "a-user", &gitlab_repositories());

    for (provider, owner) in [(GITHUB, "an-org"), (GITLAB, "a-user")] {
        let whole = list_repositories(&emulator, provider, owner, None, None).await;
        let expected = reported_paths("the whole listing", &whole);

        for page_size in 1..=3i32 {
            let case = format!("{provider} {owner} in pages of {page_size}");
            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            // One page per repository at worst, plus one call that must not need another.
            for _ in 0..=expected.len() {
                let reply = list_repositories(
                    &emulator,
                    provider,
                    owner,
                    Some(page_size),
                    token.as_deref(),
                )
                .await;
                let page = reported_paths(&case, &reply);
                assert!(
                    page.len() <= page_size as usize,
                    "case {case:?}: expected at most {page_size} entries in a page, got {page:?}"
                );
                walked.extend(page);
                token = next_token(&reply);
                if token.is_none() {
                    break;
                }
            }
            assert_eq!(
                token, None,
                "case {case:?}: expected the walk to end without a NextToken, got {token:?}"
            );
            assert_eq!(
                walked, expected,
                "case {case:?}: expected the whole listing once, in order, got {walked:?}"
            );
        }
    }
}

/// RULE: a continuation token names a position in the listing that issued it, so a token
/// from another connected account's listing is refused as a bad request rather than
/// resuming a walk over a different collection.
#[tokio::test]
async fn a_token_issued_for_another_account_is_refused() {
    let emulator = Emulator::new();
    connect_repositories(&emulator, GITHUB, "an-org", &github_repositories());
    connect_repositories(&emulator, GITHUB, "another-org", &github_repositories());
    connect_repositories(&emulator, GITLAB, "an-org", &gitlab_repositories());

    let first = list_repositories(&emulator, GITHUB, "an-org", Some(1), None).await;
    let token = next_token(&first).expect(
        "case \"a first page of one\": expected a NextToken while repositories are left",
    );

    for (case, provider, owner) in [
        ("the same provider, another owner", GITHUB, "another-org"),
        ("the same owner, the other provider", GITLAB, "an-org"),
    ] {
        let reply = list_repositories(&emulator, provider, owner, None, Some(&token)).await;
        let message = reply.refused(case, 400, "ValidationException");
        let expected = invalid_next_token_message("ListRepositories");
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // A value no listing of this service ever issued is refused the same way.
    let reply = list_repositories(&emulator, GITHUB, "an-org", None, Some("not-a-token")).await;
    let message = reply.refused("a token this service never issued", 400, "ValidationException");
    let expected = invalid_next_token_message("ListRepositories");
    assert_eq!(
        message, expected,
        "case \"a token this service never issued\": expected {expected:?}, got {message:?}"
    );
}

/// RULE: a provider and owner pair this account holds no connection to is refused with the
/// modelled `GitConnectionDisconnectedException` (HTTP 409) — never served as an empty
/// listing, and never reported as unimplemented.
#[tokio::test]
async fn a_listing_without_a_connection_to_the_account_is_refused() {
    let emulator = Emulator::new();
    // One connection exists: GitHub's `an-org`. Every row below names another pair.
    connect_repositories(&emulator, GITHUB, "an-org", &github_repositories());

    for (case, provider, owner) in [
        ("no connection at all to that owner", GITHUB, "another-org"),
        ("the same owner at the other provider", GITLAB, "an-org"),
        ("an owner that differs only in case", GITHUB, "An-Org"),
    ] {
        let reply = list_repositories(&emulator, provider, owner, None, None).await;
        let message = reply.refused(case, 409, "GitConnectionDisconnectedException");
        let expected = git_connection_disconnected_message(provider);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// RULE: a connected account that exposes no repository at all is an empty listing with no
/// `NextToken` — the connection exists, so the read is served rather than refused.
#[tokio::test]
async fn a_connected_account_with_no_repositories_lists_nothing() {
    let emulator = Emulator::new();
    connect_repositories(&emulator, GITLAB, "a-user", &[]);

    let reply = list_repositories(&emulator, GITLAB, "a-user", None, None).await;
    let entries = reported("a connection holding no repository", &reply);
    assert!(
        entries.is_empty(),
        "case \"a connection holding no repository\": expected an empty listing, got {entries:?}"
    );
    assert_eq!(
        next_token(&reply),
        None,
        "case \"a connection holding no repository\": expected no NextToken, got {:?}",
        reply.body
    );
}
