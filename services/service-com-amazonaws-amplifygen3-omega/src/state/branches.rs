// SPDX-License-Identifier: CC0-1.0

//! The branches of an environment's backend: the ARN one is addressed by, and the sentence
//! this service states about a branch it holds none of.
//!
//! A branch is addressed by three names — the app that holds it, the environment within that
//! app, and its own name (`smithy_query query="shape",shape="Branch"`, whose ARN template is
//! `app/{AppName}/environment/{EnvironmentName}/branch/{BranchName}`) — while the operations
//! that act on a branch's DATA carry those three names as one `BranchArn`. Reading that ARN
//! back into the three names is [`parse_branch_arn`], and writing the three names as one ARN
//! is [`branch_arn`]; both are here once, so an operation that mints a branch ARN and one
//! that resolves it cannot disagree about the form.
//!
//! An environment holds a branch only once something creates one: the model gives this
//! service no `CreateBranch`, so a branch comes into being where a deployment runs against an
//! environment (its `GitBranchName` is "the name of the Git branch that the branch was
//! created for", `smithy_query query="shape",shape="BranchSummary"`) or where a restore
//! copies one (`RestoreBranch`). Until then an environment has no branches, and a branch ARN
//! addressed to one names a branch that does not exist ([`BRANCH_DOES_NOT_EXIST`]).
//!
//! What a branch's restore WINDOW is, is derived here rather than in each handler
//! ([`super::Environment::restore_window`]), so two operations cannot report one branch's
//! window differently.

use std::time::{Duration, SystemTime};


/// The three names a `BranchArn` carries, as borrows into the ARN that was read.
///
/// Held as borrows for the same reason [`::service_common::arn::Arn`] is: resolving a branch
/// allocates nothing, and the names are the request's own bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BranchArnParts<'a> {
    /// The app the branch's environment belongs to.
    pub app_name: &'a str,
    /// The environment within that app the branch belongs to.
    pub environment_name: &'a str,
    /// The branch's own name within that environment.
    pub branch_name: &'a str,
}

/// The ARN of the branch named `branch_name` of the environment whose ARN is
/// `environment_arn`: that ARN plus `/branch/<BranchName>`.
///
/// The third step of the same form [`super::app_arn`] and [`super::environment_arn`] build,
/// which the model's own `BranchArn` pattern describes
/// (`smithy_query query="shape",shape="BranchArn"`).
pub fn branch_arn(environment_arn: &str, branch_name: &str) -> String {
    format!("{environment_arn}/branch/{branch_name}")
}

/// The three names `branch_arn` addresses a branch of THIS service by, or `None` when the
/// value is not a branch ARN of this service at all.
///
/// A value is one when it is a well-formed resource ARN of this service's namespace
/// ([`::service_common::arn::parse_of`], this workspace's one caller-supplied-ARN parse)
/// whose resource field is the branch template's six segments with all three names
/// non-empty. The partition, Region and account fields are the caller's: this store holds
/// one account's apps under their names, so the names are what resolve a branch.
pub fn parse_branch_arn(branch_arn: &str) -> Option<BranchArnParts<'_>> {
    let arn = ::service_common::arn::parse_of(branch_arn, super::ARN_SERVICE)?;
    let mut segments = arn.resource.split('/');
    let parts = BranchArnParts {
        app_name: segment(&mut segments, "app")?,
        environment_name: segment(&mut segments, "environment")?,
        branch_name: segment(&mut segments, "branch")?,
    };
    // Nothing may follow the branch name: a value carrying another segment addresses
    // something else, not a branch.
    segments.next().is_none().then_some(parts)
}

/// The next name of a resource path, when the segment before it is the collection
/// `collection` and the name itself is not empty.
fn segment<'a>(
    segments: &mut impl Iterator<Item = &'a str>,
    collection: &str,
) -> Option<&'a str> {
    if segments.next()? != collection {
        return None;
    }
    segments.next().filter(|name| !name.is_empty())
}

/// The `ResourceNotFoundException` message for a branch ARN that names no branch this
/// account holds.
///
/// Recorded behaviour: a branch ARN is one value naming one resource, so the sentence is
/// about THAT resource and carries no variable part — it is the same sentence whichever
/// segment of the ARN resolves to nothing (the app, the environment within it, or the branch
/// itself), because all three say the branch the request named does not exist. Unlike this
/// service's app and environment sentences, which are stated about a NAME the request carried
/// ([`super::app_not_found_message`]), there is nothing here to interpolate.
pub const BRANCH_DOES_NOT_EXIST: &str = "The specified branch does not exist.";

/// The `ValidationException` message for a branch ARN that names a branch of an environment
/// whose data no restore reaches.
///
/// The restore window is the window of ONE branch: "Returns the point-in-time restore window
/// for the production branch" (`smithy_query query="doc",shape="GetRestoreWindow"`), whose ARN
/// is "the ARN of the production branch of the Production environment. Other branches can't be
/// restored" (the same query's `BranchArn` member). A branch of an environment that is not the
/// app's Production environment is one of those others, so the sentence states the rule the
/// request broke and, like the sentence above, has nothing to interpolate.
pub const BRANCH_NOT_RESTORABLE: &str =
    "Only the production branch of the Production environment can be restored.";

/// How many seconds a day of backup retention keeps a branch's data for.
const SECONDS_PER_DAY: u64 = 24 * 60 * 60;

/// One branch of an environment's backend, as the operations that read it report it.
#[derive(Debug, Clone)]
pub struct Branch {
    /// The name this branch is addressed by within its environment, and the key it is stored
    /// under.
    pub branch_name: String,
    /// The ARN minted for it, from [`branch_arn`].
    pub branch_arn: String,
    /// "The name of the Git branch that the branch was created for. Present only for a branch
    /// that was created for a Git branch" (`smithy_query query="shape",shape="BranchSummary"`),
    /// so absent for one a restore created.
    pub git_branch_name: Option<String>,
    /// When the branch was created.
    pub created_at: SystemTime,
    /// The earliest instant this branch's own data reaches back to: the instant its first
    /// deployment completed, and `None` while it has had none.
    ///
    /// What makes a restore window unavailable — "If no restore window is available yet, for
    /// example because the production branch has no completed deployment, the response omits
    /// both times" (`smithy_query query="doc",shape="GetRestoreWindow"`) — and the floor the
    /// window's earliest end is taken from, because no backup reaches further back than the
    /// data does.
    pub restorable_from: Option<SystemTime>,
}

impl Branch {
    /// A branch named `branch_name` of the environment whose ARN is `environment_arn`, created
    /// at `created_at` for the Git branch `git_branch_name`, with no data to restore yet.
    pub fn new(
        environment_arn: &str,
        branch_name: &str,
        git_branch_name: Option<&str>,
        created_at: SystemTime,
    ) -> Self {
        Self {
            branch_name: branch_name.to_string(),
            branch_arn: branch_arn(environment_arn, branch_name),
            git_branch_name: git_branch_name.map(str::to_string),
            created_at,
            restorable_from: None,
        }
    }
}

/// The range of times a branch's data can be restored to: "the range of times that you can
/// specify in a RestoreBranch request" (`smithy_query query="doc",shape="GetRestoreWindow"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestoreWindow {
    /// "The earliest time that you can restore the production branch to."
    pub earliest: SystemTime,
    /// "The latest time that you can restore the production branch to."
    pub latest: SystemTime,
}

impl super::Environment {
    /// The branch `branch_name` addresses within this environment.
    pub fn branch(&self, branch_name: &str) -> Option<&Branch> {
        self.branches.get(branch_name)
    }

    /// Whether this environment is the app's Production environment, the one whose branch a
    /// restore reaches (`smithy_query query="doc",shape="GetRestoreWindow"`, member
    /// `BranchArn`: "the ARN of the production branch of the Production environment. Other
    /// branches can't be restored").
    pub fn is_production(&self) -> bool {
        self.environment_type == super::APP_ENVIRONMENT_TYPE_PRODUCTION
    }

    /// The window `branch` can be restored to at `now`, and `None` while it has none.
    ///
    /// DERIVED, never stored: the latest end "advances continuously"
    /// (`smithy_query query="doc",shape="GetRestoreWindow"`), so it is the instant the window
    /// is asked for, and the earliest end is as far back as this environment's database keeps
    /// its automated backups ([`Self::backup_retention`]) but no further than the branch's own
    /// data reaches ([`Branch::restorable_from`]) — which is also why a branch with no data to
    /// restore has no window at all.
    pub fn restore_window(&self, branch: &Branch, now: SystemTime) -> Option<RestoreWindow> {
        let restorable_from = branch.restorable_from?;
        let earliest = match self
            .backup_retention()
            .and_then(|retention| now.checked_sub(retention))
        {
            Some(horizon) => restorable_from.max(horizon),
            None => restorable_from,
        };
        (earliest <= now).then_some(RestoreWindow {
            earliest,
            latest: now,
        })
    }

    /// How far back this environment's database can be restored, and `None` when it states no
    /// retention of its own.
    ///
    /// `BackupRetentionDays` is "the number of days that automated backups are kept. This is
    /// also how far back the environment's database can be restored"
    /// (`smithy_query query="shape",shape="DatabaseConfig"`). An environment stores the member
    /// exactly as its create or update stated it, and "an absent member uses the plan's
    /// default" — a value this model does not state — so an environment that states none
    /// bounds its window by its branch's own data alone.
    fn backup_retention(&self) -> Option<Duration> {
        let days = self
            .backend
            .as_ref()?
            .database
            .as_ref()?
            .backup_retention_days?;
        u64::try_from(days)
            .ok()?
            .checked_mul(SECONDS_PER_DAY)
            .map(Duration::from_secs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a branch ARN reads back into exactly the three names it was written with, and a
    /// value that is not one reads as no branch at all.
    #[test]
    fn a_branch_arn_reads_back_into_the_names_it_names() {
        let app_arn = super::super::app_arn("us-east-1", "an-app");
        let environment_arn = super::super::environment_arn(&app_arn, "production");
        let arn = branch_arn(&environment_arn, "production-1");
        let parsed = parse_branch_arn(&arn);
        assert_eq!(
            parsed,
            Some(BranchArnParts {
                app_name: "an-app",
                environment_name: "production",
                branch_name: "production-1",
            }),
            "case \"a minted branch ARN\" ({arn}): expected the three names it was minted \
             from, got {parsed:?}"
        );
    }

    /// RULE: only this service's own branch ARNs resolve a branch; every other value names
    /// none, whichever part of the form it breaks.
    #[test]
    fn a_value_that_is_no_branch_arn_of_this_service_names_no_branch() {
        for (case, value) in [
            ("an app ARN", "arn:aws:amplifygen3:us-east-1:000000000000:app/an-app"),
            (
                "an environment ARN",
                "arn:aws:amplifygen3:us-east-1:000000000000:app/an-app/environment/production",
            ),
            (
                "a segment past the branch name",
                "arn:aws:amplifygen3:us-east-1:000000000000:app/an-app/environment/production/\
                 branch/main/extra",
            ),
            (
                "an empty branch name",
                "arn:aws:amplifygen3:us-east-1:000000000000:app/an-app/environment/production/\
                 branch/",
            ),
            (
                "another vendor's branch",
                "arn:aws:amplify:us-east-1:000000000000:app/an-app/environment/production/branch/\
                 main",
            ),
            (
                "another resource of this service",
                "arn:aws:amplifygen3:us-east-1:000000000000:source-upload/an-upload",
            ),
            ("no ARN at all", "an-app/production/main"),
        ] {
            let parsed = parse_branch_arn(value);
            assert!(
                parsed.is_none(),
                "case {case:?} ({value}): expected no branch, got {parsed:?}"
            );
        }
    }
}
