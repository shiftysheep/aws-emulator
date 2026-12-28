// SPDX-License-Identifier: CC0-1.0

//! The Git provider accounts this AWS account is connected to, and the repository contents
//! the operations that read a connected repository answer from.
//!
//! A connection is the account-level grant a caller makes to one GitHub or GitLab account
//! ("Lists the GitHub and GitLab accounts that are connected to your AWS account in this
//! Region", `smithy_query query="operation" operation="ListGitConnections"`), so it is
//! addressed by the pair the read operations carry: the `GitProvider` and the `Owner`
//! "account that the Git connection is for". Each connection holds the repositories that
//! account exposes, each repository the branches it has, and each branch the files on it —
//! the tree `GetFile` and `GetFolder` read, in the one place both read it from, so the two
//! cannot report one repository differently.
//!
//! Nothing here is derived from a request: a read of a provider+owner this store holds no
//! connection for is the `GitConnectionDisconnectedException` (HTTP 409) the model declares
//! for exactly that state ("The Git connection doesn't exist, or the Git provider no longer
//! accepts its access"), which is what an account that has authorized no provider sees.

use std::collections::BTreeMap;
use std::time::SystemTime;

/// `GitProvider`'s value for GitHub (`smithy_query shape=GitProvider`, whose values are
/// `GITHUB` and `GITLAB`).
pub const GIT_PROVIDER_GITHUB: &str = "GITHUB";

/// `GitProvider`'s value for GitLab.
pub const GIT_PROVIDER_GITLAB: &str = "GITLAB";

/// The branch a repository is reported as having as its default when the store holds no
/// other statement about it — "The repository's default branch, such as main"
/// (`smithy_query shape=RepositorySummary`, member `DefaultBranch`), which is the name git
/// itself, GitHub and GitLab give the first branch of a new repository.
pub const DEFAULT_BRANCH_NAME: &str = "main";

/// The largest file a read of a connected repository serves, in bytes: "Files can be up to
/// 1 MiB" (`smithy_query query="doc",shape="GetFile"`). A larger file is refused rather
/// than truncated, because a truncated file would read as the file's contents.
pub const MAX_FILE_BYTES: usize = 1024 * 1024;

/// One connected Git provider account, as the operations that read it report it.
#[derive(Debug, Clone, Default)]
pub struct GitConnection {
    /// The `GitProvider` the connection is to, one of [`GIT_PROVIDER_GITHUB`] and
    /// [`GIT_PROVIDER_GITLAB`].
    pub provider: String,
    /// "The account that the Git connection is for. The value depends on the provider: For
    /// GitHub, specify the user or organization name. For GitLab, specify the user name."
    pub owner: String,
    /// The repositories that account exposes, keyed by the full path the provider addresses
    /// each by ("The full path of the repository in the Git provider, for example
    /// my-org/my-app"). A `BTreeMap`, so a listing of them walks one total order.
    pub repositories: BTreeMap<String, GitRepository>,
}

impl GitConnection {
    /// A connection to `owner`'s account at `provider`, holding no repositories yet.
    pub fn new(provider: &str, owner: &str) -> Self {
        Self {
            provider: provider.to_string(),
            owner: owner.to_string(),
            repositories: BTreeMap::new(),
        }
    }

    /// The repository `repository_path` addresses within this connection.
    pub fn repository(&self, repository_path: &str) -> Option<&GitRepository> {
        self.repositories.get(repository_path)
    }

    /// The repositories of this connection in the order a listing of them walks, which is
    /// the order [`repository_order_key`] states for the provider the connection is to.
    pub fn repositories_in_listing_order(&self) -> Vec<&GitRepository> {
        let mut ordered: Vec<&GitRepository> = self.repositories.values().collect();
        ordered.sort_by_key(|repository| repository_order_key(&self.provider, repository));
        ordered
    }
}

/// One repository of a connected account.
#[derive(Debug, Clone, Default)]
pub struct GitRepository {
    /// The full path the provider addresses it by, and the key it is stored under.
    pub repository_path: String,
    /// "The repository's default branch, such as main" — a property of the repository in
    /// the provider, so it is held here rather than guessed per read. Blank for a
    /// repository the store holds no statement about, which is reported as
    /// [`DEFAULT_BRANCH_NAME`].
    pub default_branch: String,
    /// "The time when the repository last changed in the Git provider"
    /// (`smithy_query shape=RepositorySummary`, member `UpdatedAt`), or `None` for a
    /// repository the store does not know that for — the member is optional, so an unknown
    /// instant is reported as absent rather than invented.
    pub updated_at: Option<SystemTime>,
    /// The branches it has, keyed by branch name, in one total order for the same reason as
    /// [`GitConnection::repositories`].
    pub branches: BTreeMap<String, GitBranch>,
}

impl GitRepository {
    /// A repository at `repository_path` with no branches yet.
    pub fn new(repository_path: &str) -> Self {
        Self {
            repository_path: repository_path.to_string(),
            default_branch: DEFAULT_BRANCH_NAME.to_string(),
            updated_at: None,
            branches: BTreeMap::new(),
        }
    }

    /// The same repository with `default_branch` as the branch the provider resolves a read
    /// with no branch to.
    #[must_use]
    pub fn with_default_branch(mut self, default_branch: &str) -> Self {
        self.default_branch = default_branch.to_string();
        self
    }

    /// The same repository last changed in the provider at `updated_at`.
    #[must_use]
    pub fn with_updated_at(mut self, updated_at: SystemTime) -> Self {
        self.updated_at = Some(updated_at);
        self
    }

    /// The branch a read reports as this repository's default: the one the store holds, or
    /// [`DEFAULT_BRANCH_NAME`] for a repository stored without one.
    pub fn reported_default_branch(&self) -> &str {
        if self.default_branch.is_empty() {
            DEFAULT_BRANCH_NAME
        } else {
            &self.default_branch
        }
    }

    /// "The name of the repository, which is the last segment of RepositoryPath"
    /// (`smithy_query query="operation" operation="ListGitBranches"`, member
    /// `RepositoryName`), so it is read off the path rather than stored a second time.
    pub fn name(&self) -> &str {
        repository_name(&self.repository_path)
    }

    /// The branch `branch` addresses within this repository.
    pub fn branch(&self, branch: &str) -> Option<&GitBranch> {
        self.branches.get(branch)
    }
}

/// One branch of one repository: the files it holds.
#[derive(Debug, Clone, Default)]
pub struct GitBranch {
    /// The files on the branch, keyed by "the path of the file, relative to the root of the
    /// repository, for example package.json", each holding that file's bytes. A `BTreeMap`,
    /// so a folder listing walks one total order over the paths.
    pub files: BTreeMap<String, Vec<u8>>,
}

impl GitBranch {
    /// The bytes of the file at `file_path` on this branch.
    pub fn file(&self, file_path: &str) -> Option<&[u8]> {
        self.files.get(file_path).map(Vec::as_slice)
    }
}

/// "The name of the repository, which is the last segment of RepositoryPath" — the segment
/// after the last separator of a provider path (`my-org/my-app`, and a GitLab subgroup path
/// `my-group/subgroup/my-app`), or the whole value when it carries no separator.
pub fn repository_name(repository_path: &str) -> &str {
    repository_path
        .split('/')
        .next_back()
        .unwrap_or(repository_path)
}

/// "The HTTPS URL for cloning the repository with Git" (`smithy_query
/// shape=RepositorySummary`, member `CloneUrl`): the provider's own clone URL for the path
/// the repository is addressed by, which is that provider's host followed by the path and
/// git's `.git` suffix. `None` for a provider outside [`GIT_PROVIDER_GITHUB`] and
/// [`GIT_PROVIDER_GITLAB`], which the modelled enum keeps off the wire — the member is
/// optional, so no URL is reported rather than one no client could clone from.
pub fn repository_clone_url(provider: &str, repository_path: &str) -> Option<String> {
    let host = match provider {
        GIT_PROVIDER_GITHUB => "github.com",
        GIT_PROVIDER_GITLAB => "gitlab.com",
        _ => return None,
    };
    Some(format!("https://{host}/{repository_path}.git"))
}

/// What separates the parts of a [`repository_order_key`]: a record separator, which no
/// repository path carries.
const ORDER_KEY_SEPARATOR: char = '\u{1e}';

/// How many digits an inverted instant is written with inside an order key: as many as the
/// largest `u64`, so every key of one listing is the same width and comparing two keys as
/// text compares the instants they carry.
const INVERTED_INSTANT_WIDTH: usize = 20;

/// The position `repository` takes in a listing of its connection's repositories, as a value
/// two repositories are ordered by and a continuation token can name.
///
/// The order depends on the provider, as the operation documents: for GitLab the listing is
/// "the projects that you're a member of, with the most recently active first"
/// (`smithy_query query="doc" shape="ListRepositories"`), so a GitLab key leads with the
/// repository's last change inverted — the most recent instant sorting first — and settles
/// ties on the path; for every other provider the documentation states no recency, so the
/// key is the path the repository is addressed by and the listing walks the one total order
/// the store already holds them in.
pub fn repository_order_key(provider: &str, repository: &GitRepository) -> String {
    match provider {
        GIT_PROVIDER_GITLAB => format!(
            "{:0width$}{ORDER_KEY_SEPARATOR}{}",
            u64::MAX - updated_at_millis(repository.updated_at),
            repository.repository_path,
            width = INVERTED_INSTANT_WIDTH,
        ),
        _ => repository.repository_path.clone(),
    }
}

/// `updated_at` as milliseconds past the epoch, and 0 for a repository whose last change the
/// store does not know — which orders it after every repository that has one, because an
/// unknown change is not a recent one.
fn updated_at_millis(updated_at: Option<SystemTime>) -> u64 {
    updated_at
        .and_then(|instant| instant.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |since_epoch| {
            u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX)
        })
}

/// The key a connection is stored and addressed under: the provider and the account it is
/// for, which is the pair every operation that reads a connected repository carries.
///
/// Stated once here rather than built at each call site, so a write and a read cannot key
/// one connection differently.
pub fn git_connection_key(provider: &str, owner: &str) -> (String, String) {
    (provider.to_string(), owner.to_string())
}

/// The Git object ID of a file's contents — "the Git object ID (blob SHA) of the file's
/// contents. It changes whenever the file's contents change" (`smithy_query
/// query="operation" operation="GetFile"`, member `Sha`).
///
/// Git's own object name for those bytes, from the one statement of it this workspace keeps
/// ([`::service_common::git_object_name::blob_object_name`]): a content address, so the same
/// contents always have the same id and different contents do not. It authenticates nothing.
pub fn git_blob_object_id(contents: &[u8]) -> String {
    ::service_common::git_object_name::blob_object_name(contents)
}

/// The provider's name as AWS writes it in prose, for the enum value the wire carries:
/// "The Git provider. Supported providers are GitHub and GitLab" (`smithy_query
/// shape=GitProvider`), whose values are `GITHUB` and `GITLAB`.
///
/// A value outside the enum cannot reach a handler — the boundary refuses it — so a value
/// this does not know is written as it arrived rather than hidden.
pub fn git_provider_display_name(provider: &str) -> &str {
    match provider {
        GIT_PROVIDER_GITHUB => "GitHub",
        GIT_PROVIDER_GITLAB => "GitLab",
        other => other,
    }
}

/// The `GitConnectionDisconnectedException` message for a provider account this store holds
/// no connection to: the sentence AWS words for that state, naming the provider the request
/// asked about.
pub fn git_connection_disconnected_message(provider: &str) -> String {
    let provider = git_provider_display_name(provider);
    format!(
        "The connection to your {provider} account is disconnected or the token has been \
         revoked. Reconnect your {provider} account and try again."
    )
}

/// The `ValidationException` message for a repository path the connected account exposes no
/// repository at.
pub fn repository_not_found_message(provider: &str, owner: &str, repository_path: &str) -> String {
    let provider = git_provider_display_name(provider);
    format!("Repository '{repository_path}' was not found in the {provider} account '{owner}'.")
}

/// The `ValidationException` message for a branch a repository does not have.
pub fn branch_not_found_message(repository_path: &str, branch: &str) -> String {
    format!("Branch '{branch}' was not found in repository '{repository_path}'.")
}

/// The `ValidationException` message for a path a branch holds no file at.
pub fn file_not_found_message(repository_path: &str, branch: &str, file_path: &str) -> String {
    format!(
        "File '{file_path}' was not found in branch '{branch}' of repository \
         '{repository_path}'."
    )
}

/// The `ValidationException` message for a file past the size a read of a connected
/// repository serves ([`MAX_FILE_BYTES`]).
pub fn file_too_large_message(file_path: &str, size: usize) -> String {
    format!(
        "File '{file_path}' is {size} bytes. Files up to {MAX_FILE_BYTES} bytes can be read \
         from a repository. To view larger files, use your Git provider."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the reported id is git's own object name for the file's contents, so contents
    /// that differ anywhere have different ids and equal contents have equal ids whatever
    /// the file is called.
    ///
    /// The expected names are git's own, as `git hash-object` reports them for these two
    /// payloads — the independent oracle the reported id is checked against.
    #[test]
    fn the_blob_id_is_gits_object_name_for_the_contents() {
        for (case, contents, expected) in [
            ("empty contents", &b""[..], "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"),
            ("one line", &b"hello\n"[..], "ce013625030ba8dba906f756967f9e9ca394464a"),
        ] {
            let actual = git_blob_object_id(contents);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected blob id {expected}, got {actual}"
            );
        }
        // A byte changed anywhere changes the id: a content address, not a length.
        assert_ne!(
            git_blob_object_id(b"hello\n"),
            git_blob_object_id(b"hellp\n"),
            "case \"one byte changed\": two different contents must not share one blob id"
        );
    }

    /// An instant `millis` milliseconds past the epoch, for the rows below.
    fn at_millis(millis: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + ::std::time::Duration::from_millis(millis)
    }

    /// RULE: a repository's reported name is the last segment of the path it is addressed
    /// by, whatever the depth of that path.
    #[test]
    fn the_reported_name_is_the_last_segment_of_the_path() {
        for (case, repository_path, expected) in [
            ("an owner and a repository", "my-org/my-app", "my-app"),
            (
                "a GitLab path carrying a subgroup",
                "my-group/subgroup/my-app",
                "my-app",
            ),
            ("a path of one segment", "my-app", "my-app"),
            (
                "a name carrying the characters a repository name may have",
                "my-org/my.app_v2-final",
                "my.app_v2-final",
            ),
        ] {
            let actual = GitRepository::new(repository_path);
            assert_eq!(
                actual.name(),
                expected,
                "case {case:?}: expected the name {expected:?}, got {:?}",
                actual.name()
            );
        }
    }

    /// RULE: the clone URL is the provider's own HTTPS clone URL for the path, and a
    /// provider this service knows no host for reports none rather than an unusable one.
    #[test]
    fn the_clone_url_is_the_providers_https_url_for_the_path() {
        for (case, provider, repository_path, expected) in [
            (
                "a GitHub repository",
                GIT_PROVIDER_GITHUB,
                "my-org/my-app",
                Some("https://github.com/my-org/my-app.git".to_string()),
            ),
            (
                "a GitLab project under a subgroup",
                GIT_PROVIDER_GITLAB,
                "my-group/subgroup/my-app",
                Some("https://gitlab.com/my-group/subgroup/my-app.git".to_string()),
            ),
            (
                "a provider outside the modelled set",
                "SOMETHING-ELSE",
                "my-org/my-app",
                None,
            ),
        ] {
            let actual = repository_clone_url(provider, repository_path);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the order a listing walks is the provider's — GitLab's most recently changed
    /// project first, and every other provider's repositories in path order — and a
    /// repository the store knows no change instant for comes after those it does.
    #[test]
    fn repositories_are_ordered_as_the_provider_documents() {
        for (case, provider, expected) in [
            (
                "GitHub orders by the path",
                GIT_PROVIDER_GITHUB,
                vec!["an-org/a-app", "an-org/b-app", "an-org/c-app", "an-org/d-app"],
            ),
            (
                "GitLab orders by the most recent change first",
                GIT_PROVIDER_GITLAB,
                vec!["an-org/c-app", "an-org/a-app", "an-org/b-app", "an-org/d-app"],
            ),
        ] {
            let mut connection = GitConnection::new(provider, "an-org");
            for (repository_path, updated_at) in [
                ("an-org/a-app", Some(2_000)),
                ("an-org/b-app", Some(1_000)),
                ("an-org/c-app", Some(3_000)),
                // No change instant at all: ordered after every repository that has one.
                ("an-org/d-app", None),
            ] {
                let mut repository = GitRepository::new(repository_path);
                if let Some(millis) = updated_at {
                    repository = repository.with_updated_at(at_millis(millis));
                }
                connection
                    .repositories
                    .insert(repository_path.to_string(), repository);
            }

            let ordered: Vec<&str> = connection
                .repositories_in_listing_order()
                .into_iter()
                .map(|repository| repository.repository_path.as_str())
                .collect();
            assert_eq!(
                ordered, expected,
                "case {case:?}: expected {expected:?}, got {ordered:?}"
            );
        }
    }

    /// RULE: the default branch a read reports is the one the store holds, and the branch
    /// name a provider gives a new repository when it holds none.
    #[test]
    fn the_reported_default_branch_is_the_stored_one() {
        for (case, repository, expected) in [
            (
                "a repository stored with its own default branch",
                GitRepository::new("an-org/an-app").with_default_branch("release-2026"),
                "release-2026",
            ),
            (
                "a repository stored without one",
                GitRepository::default(),
                DEFAULT_BRANCH_NAME,
            ),
            (
                "a repository created by path alone",
                GitRepository::new("an-org/an-app"),
                DEFAULT_BRANCH_NAME,
            ),
        ] {
            let actual = repository.reported_default_branch();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
