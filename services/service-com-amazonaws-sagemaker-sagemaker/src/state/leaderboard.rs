// SPDX-License-Identifier: CC0-1.0

//! The LEADERBOARD slice of this service's state: the [`Leaderboard`] record
//! `CreateLeaderboard` writes and `GetLeaderboard` replays, with its ARN kind, its bound,
//! its refusal wording and the lookups that belong to it.
//!
//! One submodule rather than more lines in [`crate::state`], because this is one resource
//! kind with its own key, quota and lookups: a reader looking for how a leaderboard is
//! stored finds all of it here, and the parent module carries a single map field for it.
//!
//! Keyed by its ARN. "The leaderboard name must be unique in your account in the current
//! Region" (`CreateLeaderboard`) and the ARN carries the Region and the account beside
//! that name, so the ARN is what identifies one leaderboard — the same reason
//! [`crate::state::Context`] and [`crate::state::Artifact`] are keyed by theirs. Every
//! other operation of the family addresses a leaderboard by ARN alone
//! (`GetLeaderboard$Arn`, `DeleteLeaderboard$Arn`, `AddCandidate$LeaderboardArn`), so the
//! key is exactly the identifier they arrive with, and an ARN of another partition, Region
//! or account resolves to no record because those fields are part of the key.
//!
//! A leaderboard is returned READY — `CreateLeaderboard` reports no status at all and
//! `GetLeaderboard` models none — so nothing about it is owed by the clock.

use super::*;

use crate::ops::types::LeaderboardRequiredMetric;

/// The ARN resource kind a leaderboard carries, i.e. the `<kind>` in [`resource_arn`].
/// Fixed by `LeaderboardArn`'s modelled pattern
/// (`^arn:(aws|aws-cn|aws-us-gov):sagemaker:[a-z0-9-]+:[0-9]{12}:leaderboard/…`), and named
/// once here so the create mints and the readers match the same ARN.
pub const LEADERBOARD_KIND: &str = "leaderboard";

/// The entity label [`does_not_exist`] names a leaderboard by — the resource TYPE name, one
/// word, as this service spells a kind there: `Leaderboard '<arn>' does not exist.`
pub const LEADERBOARD_ENTITY: &str = "Leaderboard";

/// The kind label the family's create-time refusal names a leaderboard by: a leaderboard is
/// created by NAME, so the sentence that refuses a name already taken names the kind in the
/// caller's own words rather than the shape's. See [`leaderboard_already_exists`].
pub const LEADERBOARD_KIND_LABEL: &str = "leaderboard";

/// See [`MODEL_QUOTA`]: the same bound on the leaderboard store, which `CreateLeaderboard`
/// answers `ResourceLimitExceeded` past.
pub const LEADERBOARD_QUOTA: usize = 1_000;

/// Why a reader could not resolve a leaderboard.
///
/// Every operation of this family addresses a leaderboard by its ARN and by nothing else,
/// so the sentence names the ARN the request carried — never a name the handler cut out of
/// it — on this service's template for a resource addressed that way
/// ([`does_not_exist`]).
pub fn leaderboard_not_found(arn: &str) -> String {
    does_not_exist(LEADERBOARD_ENTITY, arn)
}

/// Why a create of a leaderboard name the account already holds in the Region signed for is
/// refused: "If a leaderboard with the same name already exists, CreateLeaderboard returns a
/// ResourceAlreadyExists error" (`CreateLeaderboard`).
///
/// The create takes a NAME rather than an ARN, so the sentence names the name the request
/// carried, the way this service's other name-collision refusals do
/// ([`inference_router_already_exists`]).
pub fn leaderboard_already_exists(name: &str) -> String {
    format!("A {LEADERBOARD_KIND_LABEL} named {name} already exists.")
}

/// Why a create presenting a `ClientToken` already spent on a DIFFERENT request is refused.
///
/// An idempotency token identifies one CALL of the operation, so a retry that changed what
/// it asks for is not the original call and is answered with the operation's modelled
/// `ConflictException` rather than with the ARN of a leaderboard it did not ask for. The
/// sentence is this service's idempotency-reuse template
/// ([`inference_router_client_token_reused`]), naming the entity and the identity of the
/// record the token was spent on.
pub fn leaderboard_client_token_reused(name: &str) -> String {
    format!(
        "Specified idempotent client token in Leaderboard with Name:{name} was used with \
         different request parameters within the idempotency window."
    )
}

/// A leaderboard created by `CreateLeaderboard`, as `GetLeaderboard` replays it.
///
/// `required_metrics` is an `Option` rather than a list resolved to the empty one, because
/// `LeaderboardRequiredMetricList` is modelled with a MINIMUM length of 1: a leaderboard
/// created without the member holds no such list at all and reports none, while an empty
/// list would be outside the modelled constraint.
///
/// `tags` is the tag set the create carried, resolved to the EMPTY list for a create that
/// mentioned none, so the tag operations report what the leaderboard holds rather than
/// deciding again what an absent member meant. `GetLeaderboard` does not report it ("To get
/// the tags of a leaderboard, use ListTags", `GetLeaderboardResponse$Tags`), so the tag
/// path is where it is read ([`ComAmazonawsSagemakerSagemakerState::tags_of`]).
#[derive(Debug, Clone)]
pub struct Leaderboard {
    pub name: String,
    pub arn: String,
    /// The `LeaderboardType` the create named, which "determines what kind of candidates
    /// the leaderboard ranks".
    pub leaderboard_type: String,
    pub description: Option<String>,
    pub required_metrics: Option<Vec<LeaderboardRequiredMetric>>,
    pub tags: Vec<Tag>,
    /// The `@idempotencyToken` the creating call presented, if any, kept so a retry of that
    /// call answers the ARN it minted instead of creating a second leaderboard
    /// ([`ComAmazonawsSagemakerSagemakerState::leaderboard_by_client_token`]).
    pub client_token: Option<String>,
    pub creation_time: SystemTime,
}

impl ComAmazonawsSagemakerSagemakerState {
    /// Whether another leaderboard fits, i.e. the store is below [`LEADERBOARD_QUOTA`].
    pub fn leaderboards_below_quota(&self) -> bool {
        self.leaderboards.len() < LEADERBOARD_QUOTA
    }

    /// The leaderboard `arn` names, or `None` when this account holds none under it in the
    /// Region signed for.
    ///
    /// The store's key IS the ARN this service mints, so the lookup is direct; the ARN is
    /// first held to the fixed fields of one of THIS account's in THIS Region
    /// ([`arn_resource`]), so a reader signing for another Region — or an ARN of another
    /// partition or account that happens to share the trailing path — finds no leaderboard.
    pub fn leaderboard(&self, region: &str, arn: &str) -> Option<&Leaderboard> {
        arn_resource(arn, region)?;
        self.leaderboards.get(arn)
    }

    /// The leaderboard a retry of `CreateLeaderboard` presenting `client_token` already
    /// created in `region`, or `None` when the token is new there.
    ///
    /// An idempotency token identifies one CALL of the operation, so the record it created
    /// is what a request presenting it again answers with — rather than a second
    /// leaderboard, or a refusal of a name the same caller already took.
    pub fn leaderboard_by_client_token(
        &self,
        region: &str,
        client_token: &str,
    ) -> Option<&Leaderboard> {
        self.leaderboards.values().find(|leaderboard| {
            leaderboard.client_token.as_deref() == Some(client_token)
                && arn_resource(&leaderboard.arn, region).is_some()
        })
    }
}
