// SPDX-License-Identifier: CC0-1.0

//! The stored Kiro profile, the status transitions the clock owes it, and the
//! projections the profile operations answer with.
//!
//! One record per `profileArn` holds everything a read of the profile reports:
//! the ARN it was minted under, its name and description, the identity source it
//! was created from, its status, the reference-tracker configuration and
//! encryption key it carries, its tags, its credit pools, and the users and
//! groups its identity source provisions. Every response member of
//! `CreateProfile`, `ListProfiles`, `UpdateProfile`, `ListUsers` and
//! `DeleteProfile` comes out of this record, so the five cannot disagree about
//! one profile.

use std::collections::BTreeMap;
use std::ops::Bound;
use std::time::{Duration, Instant};

use crate::ops::types::{
    ConflictException, CreateProfileInput, CreditPool, ExternalIdentityDetails, IdentityDetails,
    IdentitySource, Name, Profile, ReferenceTrackerConfiguration, ResourceNotFoundException,
    SSOIdentityDetails, Tag, User, ValidationException,
};
use crate::state::{
    encode_page_token, ComAmazonawsKiroadminKirocontrolplaneqdeveloperserviceState, ARN_SERVICE,
};

/// `ProfileStatus`' settled value: "The profile is ready to use."
pub const PROFILE_STATUS_ACTIVE: &str = "ACTIVE";

/// `ProfileStatus` while `CreateProfile`'s work is outstanding: that operation
/// documents "Creation is asynchronous: the profile status is `CREATING` until
/// it is `ACTIVE` or `CREATE_FAILED`."
pub const PROFILE_STATUS_CREATING: &str = "CREATING";

/// `ProfileStatus` while `UpdateProfile`'s work is outstanding: that operation
/// documents "The update is asynchronous: the profile status is `UPDATING` until
/// the update finishes, and then `ACTIVE`."
pub const PROFILE_STATUS_UPDATING: &str = "UPDATING";

/// `ProfileStatus` while `DeleteProfile`'s work is outstanding: that operation
/// documents "Deletion is asynchronous: the profile status is `DELETING` until
/// the profile is removed or `DELETE_FAILED`."
pub const PROFILE_STATUS_DELETING: &str = "DELETING";

/// How long after the call that starts one of the three asynchronous
/// transitions above it falls due.
///
/// An emulator-chosen span, not a documented one: the model says each of the
/// three is asynchronous but names no duration. It is deliberately not zero, so
/// a caller acting straight after the call still observes the transient status
/// and the state errors that go with it, and it is recorded as a due instant
/// rather than waited for, so nothing sleeps.
pub const PROVISIONING_SPAN: Duration = Duration::from_secs(3);

/// How long a `CreateProfile` client token replays the profile it created:
/// `CreateProfileRequest$clientToken` documents "If you retry a request with the
/// same client token within 8 hours, Kiro returns the profile that the first
/// request created."
pub const CLIENT_TOKEN_LIFETIME: Duration = Duration::from_secs(8 * 60 * 60);

/// How many `CreateProfile` client tokens the store remembers at once, after
/// which the one falling due soonest is forgotten early.
///
/// An emulator-chosen bound, not an AWS-published limit: it keeps a caller that
/// loops on create-and-delete with a fresh token each time from growing this
/// process's memory for as long as it keeps asking.
pub const MAX_CREATE_TOKENS: usize = 64;

/// How many profiles one account can hold: `CreateProfile` documents "An account
/// can have one profile."
pub const MAX_PROFILES_PER_ACCOUNT: usize = 1;

/// How many characters a minted profile id has: `ProfileArn`'s pattern admits
/// `([a-zA-Z0-9]{12}|[a-z0-9]{24})` after `profile/`, and a minted id is written
/// in the first of those two forms.
pub const PROFILE_ID_CHARACTERS: usize = 12;

/// The `SubscriptionStartType` that makes `jitSubscriptionRoleArn` required:
/// `ExternalIdentitySource$jitSubscriptionRoleArn` documents "Required when
/// `subscriptionStartType` is `JUST_IN_TIME`, and not allowed otherwise."
pub const SUBSCRIPTION_START_TYPE_JUST_IN_TIME: &str = "JUST_IN_TIME";

/// `ValidationExceptionReason` for a member of the request that isn't valid: "A
/// field in the request isn't valid."
pub const REASON_FIELD_VALIDATION_FAILED: &str = "FieldValidationFailed";

/// `arn:aws:codewhisperer:{region}:{account}:profile/{profileId}` — `ProfileArn`'s
/// pattern, with the account segment every emulated ARN carries.
#[must_use]
pub fn profile_arn(region: &str, profile_id: &str) -> String {
    ::engine::emulator_arn(ARN_SERVICE, region, &format!("profile/{profile_id}"))
}

/// How every profile operation words an ARN that names no stored profile: the
/// model's own `ResourceNotFoundException` text ("The specified resource doesn't
/// exist."), naming the identifier the request carried.
#[must_use]
pub fn profile_not_found(requested_arn: &str) -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: format!("The profile {requested_arn} doesn't exist."),
    }
}

/// How a write words a profile whose previous asynchronous transition has not
/// finished: the request conflicts with the current state of the resource, and
/// the state is the status the profile is in.
#[must_use]
pub fn profile_not_settled(requested_arn: &str, status: &str) -> ConflictException {
    ConflictException {
        message: format!(
            "The profile {requested_arn} has status {status}. Wait until its status is \
             {PROFILE_STATUS_ACTIVE} and try the request again."
        ),
    }
}

/// How `CreateProfile` words a second profile for an account that already holds
/// one: the documented limit, and the profile already holding the account's one
/// slot.
#[must_use]
pub fn account_already_has_a_profile(existing_arn: &str) -> ConflictException {
    ConflictException {
        message: format!(
            "The profile {existing_arn} already exists in this account. An account can have one \
             profile."
        ),
    }
}

/// How `CreateProfile` words a client token reused for a different request:
/// `clientToken` documents "If you reuse the token with a different identity
/// source, profile name, or reference tracker configuration, the request fails
/// with a `ConflictException`."
#[must_use]
pub fn client_token_reused(client_token: &str) -> ConflictException {
    ConflictException {
        message: format!(
            "The client token {client_token} was already used with a different identity source, \
             profile name, or reference tracker configuration."
        ),
    }
}

/// How a listing words a `nextToken` this store did not mint.
#[must_use]
pub fn invalid_next_token() -> ValidationException {
    field_validation_failed("The value of nextToken isn't valid. Use the nextToken that the previous response returned.")
}

/// How an operation words a member of the request that isn't valid, with the
/// modelled reason for exactly that.
#[must_use]
pub fn field_validation_failed(message: impl Into<String>) -> ValidationException {
    ValidationException {
        message: message.into(),
        reason: REASON_FIELD_VALIDATION_FAILED.to_string(),
    }
}

/// One user the profile's identity source provisions — the three members of the
/// `User` shape `ListUsers` and `BatchDescribeUsers` report.
#[derive(Debug, Clone, Default)]
pub struct UserRecord {
    pub user_id: String,
    pub name: Option<String>,
    pub full_name: Option<Name>,
}

impl UserRecord {
    /// The stored user as the `User` shape a read reports it in.
    #[must_use]
    pub fn projection(&self) -> User {
        User {
            user_id: self.user_id.clone(),
            name: self.name.clone(),
            full_name: self.full_name.clone(),
        }
    }
}

/// One group the profile's identity source provisions — the two members of the
/// `Group` shape `ListGroups` and `BatchDescribeGroups` report.
#[derive(Debug, Clone, Default)]
pub struct GroupRecord {
    pub group_id: String,
    pub name: Option<String>,
}

/// What a `CreateProfile` client token replays: the profile the first request
/// carrying it created, a digest of the request members the token is bound to,
/// and the instant the token stops replaying.
#[derive(Debug, Clone)]
pub struct CreateToken {
    pub profile_arn: String,
    pub request_digest: String,
    pub expires_at: Instant,
}

/// The digest a `CreateProfile` client token is bound to: the three members
/// `clientToken` documents a reuse as conflicting on — the identity source, the
/// profile name and the reference tracker configuration.
///
/// The mixing is the workspace's one stable mixing function
/// ([`service_common::stable_hex_id`], SHA-256 over the parts).
#[must_use]
pub fn create_request_digest(
    identity_source: &IdentitySource,
    profile_name: &str,
    reference_tracker: &ReferenceTrackerConfiguration,
) -> String {
    // A separator no member's grammar admits, so two different member lists
    // whose concatenation coincides still mix differently.
    const SEPARATOR: char = '\u{1}';
    let identity = match identity_source {
        IdentitySource::ssoIdentitySource(sso) => format!(
            "sso{SEPARATOR}{}{SEPARATOR}{}",
            sso.instance_arn,
            sso.sso_region.as_deref().unwrap_or_default()
        ),
        IdentitySource::externalIdentitySource(external) => {
            let claims = external.oidc_claim_keys.as_ref().map_or_else(
                String::new,
                |keys| {
                    format!(
                        "{}{SEPARATOR}{}{SEPARATOR}{}",
                        keys.token_id_claim_key, keys.user_id_claim_key, keys.app_claim_key
                    )
                },
            );
            format!(
                "external{SEPARATOR}{}{SEPARATOR}{}{SEPARATOR}{}{SEPARATOR}{}{SEPARATOR}{claims}",
                external.issuer_url,
                external.client_id,
                external
                    .subscription_start_type
                    .as_deref()
                    .unwrap_or_default(),
                external
                    .jit_subscription_role_arn
                    .as_deref()
                    .unwrap_or_default(),
            )
        }
    };
    ::service_common::stable_hex_id(&[
        &identity,
        profile_name,
        &reference_tracker.recommendations_with_references,
    ])
}

/// The instant a transition started at `at` falls due: one
/// [`PROVISIONING_SPAN`] later, or `at` itself where the monotonic clock has no
/// room left for the span (which no span a service records comes near).
fn settle_instant(at: Instant) -> Instant {
    at.checked_add(PROVISIONING_SPAN).unwrap_or(at)
}

/// One stored profile.
#[derive(Debug, Clone)]
pub struct ProfileRecord {
    pub arn: String,
    pub profile_name: String,
    pub description: Option<String>,
    pub identity_source: IdentitySource,
    pub status: String,
    /// The instant the status this profile is in settles, and `None` for a
    /// profile the clock owes nothing. A `DELETING` profile settles by being
    /// removed; every other transient status settles to
    /// [`PROFILE_STATUS_ACTIVE`].
    pub settles_at: Option<Instant>,
    pub reference_tracker: ReferenceTrackerConfiguration,
    pub kms_key_arn: Option<String>,
    pub tags: Vec<Tag>,
    /// `Profile$creditPools` — "The profile's credit pool. Absent until the
    /// credit pool is created." Nothing creates one yet, so this stays empty and
    /// the member is reported absent rather than as an empty list.
    pub credit_pools: Vec<CreditPool>,
    /// The users the profile's identity source provisions, keyed by `userId`. A
    /// `BTreeMap` so `ListUsers` reports one stable order and a `nextToken`
    /// resumes after a key.
    pub users: BTreeMap<String, UserRecord>,
    /// The groups the profile's identity source provisions, keyed by `groupId`.
    pub groups: BTreeMap<String, GroupRecord>,
}

impl ProfileRecord {
    /// The record a create persists: the ARN it was minted under, the members
    /// `requested` carried, and the `CREATING` status the create documents,
    /// settling [`PROVISIONING_SPAN`] after `at`.
    ///
    /// `clientToken` is not part of the record: it binds a retry to the profile
    /// this create made ([`CreateToken`]), not the profile to a token.
    #[must_use]
    pub fn new(arn: String, requested: CreateProfileInput, at: Instant) -> Self {
        Self {
            arn,
            profile_name: requested.profile_name,
            description: requested.description,
            identity_source: requested.identity_source,
            status: PROFILE_STATUS_CREATING.to_string(),
            settles_at: Some(settle_instant(at)),
            reference_tracker: requested.reference_tracker_configuration,
            kms_key_arn: requested.kms_key_arn,
            tags: requested.tags.unwrap_or_default(),
            credit_pools: Vec::new(),
            users: BTreeMap::new(),
            groups: BTreeMap::new(),
        }
    }

    /// Put the profile into a transient `status` the clock settles
    /// [`PROVISIONING_SPAN`] after `at`.
    pub fn start_transition(&mut self, status: &str, at: Instant) {
        self.status = status.to_string();
        self.settles_at = Some(settle_instant(at));
    }

    /// Whether this profile is settled, so a write may start a new transition on
    /// it.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.status == PROFILE_STATUS_ACTIVE
    }

    /// Write the members an update carries, leaving every member it omits as it
    /// was stored.
    pub fn apply_update(
        &mut self,
        profile_name: Option<String>,
        description: Option<String>,
        reference_tracker: Option<ReferenceTrackerConfiguration>,
        kms_key_arn: Option<String>,
    ) {
        if let Some(profile_name) = profile_name {
            self.profile_name = profile_name;
        }
        if let Some(description) = description {
            self.description = Some(description);
        }
        if let Some(reference_tracker) = reference_tracker {
            self.reference_tracker = reference_tracker;
        }
        if let Some(kms_key_arn) = kms_key_arn {
            self.kms_key_arn = Some(kms_key_arn);
        }
    }

    /// `Profile$identityDetails` — "The identity source that the profile's users
    /// and groups come from", read out of the source the create persisted.
    #[must_use]
    pub fn identity_details(&self) -> IdentityDetails {
        match &self.identity_source {
            IdentitySource::ssoIdentitySource(sso) => {
                IdentityDetails::ssoIdentityDetails(SSOIdentityDetails {
                    instance_arn: sso.instance_arn.clone(),
                    sso_region: sso.sso_region.clone(),
                })
            }
            IdentitySource::externalIdentitySource(external) => {
                IdentityDetails::externalIdentityDetails(ExternalIdentityDetails {
                    issuer_url: Some(external.issuer_url.clone()),
                    client_id: Some(external.client_id.clone()),
                    // "The SCIM endpoint your identity provider uses to
                    // provision users and groups to Kiro": nothing in this
                    // emulator serves a SCIM endpoint, so none is reported
                    // rather than an address no client could reach.
                    scim_endpoint: None,
                    subscription_start_type: external.subscription_start_type.clone(),
                    jit_subscription_role_arn: external.jit_subscription_role_arn.clone(),
                })
            }
        }
    }

    /// One `ListProfiles` entry: the six members `Profile` declares, every one
    /// read out of this record.
    #[must_use]
    pub fn projection(&self) -> Profile {
        Profile {
            arn: self.arn.clone(),
            identity_details: Some(self.identity_details()),
            profile_name: self.profile_name.clone(),
            description: self.description.clone(),
            status: Some(self.status.clone()),
            credit_pools: (!self.credit_pools.is_empty()).then(|| self.credit_pools.clone()),
        }
    }

    /// One page of this profile's users, in `userId` order, resuming after the
    /// key a previous page ended on.
    ///
    /// The second member is the `nextToken` for the page after this one, and is
    /// present only while entries remain — a page that exhausted the set ends
    /// the listing.
    #[must_use]
    pub fn page_users(
        &self,
        token_key: &::service_common::page_tokens::PageTokenKey,
        after: Option<&str>,
        page_size: usize,
    ) -> (Vec<User>, Option<String>) {
        page(&self.users, token_key, after, page_size, UserRecord::projection)
    }
}

impl ComAmazonawsKiroadminKirocontrolplaneqdeveloperserviceState {
    /// Materialise every transition the clock has already made due, as of `now`.
    ///
    /// Every profile operation calls this first, including the two reporting
    /// ones: what it writes was owed at the same instant even if nobody had
    /// called, so a listing shows the status the clock already settled rather
    /// than the one the last write left. Nothing here depends on the call that
    /// triggered it.
    pub fn settle_due(&mut self, now: Instant) {
        let mut removed: Vec<String> = Vec::new();
        for (arn, record) in &mut self.profiles {
            let Some(due) = record.settles_at else {
                continue;
            };
            if due > now {
                continue;
            }
            record.settles_at = None;
            if record.status == PROFILE_STATUS_DELETING {
                removed.push(arn.clone());
            } else {
                record.status = PROFILE_STATUS_ACTIVE.to_string();
            }
        }
        for arn in removed {
            self.profiles.remove(&arn);
            // A token that replayed the removed profile replays nothing now, so
            // it is forgotten with it rather than naming an ARN the store no
            // longer holds.
            self.create_tokens
                .retain(|_, token| token.profile_arn != arn);
        }
        // A client token stops replaying when its documented lifetime is up.
        self.create_tokens
            .retain(|_, token| token.expires_at > now);
    }

    /// Mint a `profileId` in the form `ProfileArn`'s pattern admits, derived
    /// from the profile's name, the region it is created in and the store's own
    /// monotonic counter, so two creates cannot mint the same id.
    pub fn mint_profile_id(&mut self, profile_name: &str, region: &str) -> String {
        self.next_profile_seq = self.next_profile_seq.wrapping_add(1);
        ::service_common::minted_base36(
            &format!("{profile_name}\u{1}{region}\u{1}{}", self.next_profile_seq),
            PROFILE_ID_CHARACTERS,
        )
    }

    /// Remember the profile a client token created, so a retry carrying it
    /// answers with that profile.
    ///
    /// Bounded by [`MAX_CREATE_TOKENS`]: at the bound the token falling due
    /// soonest is forgotten, so the store a caller can grow by retrying with a
    /// fresh token each time is capped.
    pub fn remember_create_token(
        &mut self,
        client_token: String,
        profile_arn: String,
        request_digest: String,
        at: Instant,
    ) {
        while self.create_tokens.len() >= MAX_CREATE_TOKENS {
            let Some(soonest) = self
                .create_tokens
                .iter()
                .min_by_key(|(_, token)| token.expires_at)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.create_tokens.remove(&soonest);
        }
        self.create_tokens.insert(
            client_token,
            CreateToken {
                profile_arn,
                request_digest,
                expires_at: at.checked_add(CLIENT_TOKEN_LIFETIME).unwrap_or(at),
            },
        );
    }

    /// One page of the stored profiles, in `profileArn` order, resuming after
    /// the key a previous page ended on.
    #[must_use]
    pub fn page_profiles(
        &self,
        after: Option<&str>,
        page_size: usize,
    ) -> (Vec<Profile>, Option<String>) {
        page(
            &self.profiles,
            &self.page_token_key,
            after,
            page_size,
            ProfileRecord::projection,
        )
    }
}

/// One page of an ordered store: at most `page_size` entries strictly after
/// `after`, each projected by `project`, and the `nextToken` resuming this page
/// — present only while entries remain.
///
/// Shared by both `@paginated` listings this slice serves, so neither can issue
/// a token the other cannot read or partition its store differently.
fn page<Record, Projection>(
    entries: &BTreeMap<String, Record>,
    token_key: &::service_common::page_tokens::PageTokenKey,
    after: Option<&str>,
    page_size: usize,
    project: impl Fn(&Record) -> Projection,
) -> (Vec<Projection>, Option<String>) {
    let lower = match after {
        Some(cursor) => Bound::Excluded(cursor),
        None => Bound::Unbounded,
    };
    let mut items = Vec::new();
    let mut next_token = None;
    let mut last_included: Option<&str> = None;
    for (key, record) in entries.range::<str, _>((lower, Bound::Unbounded)) {
        if items.len() >= page_size {
            // At least one entry is left over, so hand back a token that
            // resumes exactly where this page ended.
            next_token = last_included.map(|cursor| encode_page_token(token_key, cursor));
            break;
        }
        items.push(project(record));
        last_included = Some(key.as_str());
    }
    (items, next_token)
}
