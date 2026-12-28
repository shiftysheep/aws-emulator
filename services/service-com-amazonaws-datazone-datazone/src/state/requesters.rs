// SPDX-License-Identifier: CC0-1.0

//! WHO is asking: the DataZone user a request speaks for, which projects that user OWNS, and
//! the user a call this service RECORDS the caller of is attributed to.
//!
//! Two questions about a caller need more than the identity this emulator publishes its own
//! credential for ([`super::caller_user_id`]): whether the principal presenting the
//! credential already OWNS a project, because what a caller owns is what it needs no
//! permission — and no review — to reach, and because a change to a project's own record is
//! that project owner's to make
//! ([`ComAmazonawsDatazoneDatazoneState::project_mutation_denied`]); and WHICH DataZone user
//! a call that records its caller as the actor names
//! ([`ComAmazonawsDatazoneDatazoneState::acting_user_id`]).
//!
//! So the principal is resolved the way every other service in this emulator resolves one:
//! from the access key id the request presented, through the token service's own resolution
//! of it in the SAME shared engine. A credential that registry minted speaks for the session
//! it was minted for; a long-term access key speaks for the IAM user the account holds it
//! for; and a key no store holds a record of — the position the credential this emulator
//! publishes at start is in — speaks for the account's own principal. A caller reading its
//! own identity through `sts:GetCallerIdentity` and this service deciding what that caller
//! owns therefore see ONE principal.
//!
//! That principal is then matched against the DataZone users the domain holds, because
//! ownership is recorded about a DataZone user: every domain holds a profile for the
//! account's own principal from the instant it exists ([`super::caller_user_profile`]),
//! `CreateUserProfile` adds one for any other identity, and a principal that ACTS in the
//! domain has one materialised for it as it acts. A principal the domain holds no profile for
//! is no DataZone user of that domain, so it owns nothing in it.
//!
//! Nothing here opens a socket: both stores live in the one engine this service was
//! constructed from.

use std::time::SystemTime;

use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_state;
use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_state;

use super::{
    ComAmazonawsDatazoneDatazoneState, Domain, MemberKind, Project, UserProfile,
    DESIGNATION_PROJECT_OWNER, MAX_USER_PROFILES_PER_DOMAIN,
};

/// The identity a request speaks for, in the spellings a stored record names a user by.
///
/// Resolved ONCE per request ([`requester`]) and passed to whatever asks what the caller
/// owns, so two rules about the same request cannot disagree about who made it.
#[derive(Debug, Clone)]
pub struct Requester {
    /// The ARN of the IAM principal the request's credential belongs to
    /// ([`caller_principal_arn`]).
    pub principal_arn: String,
    /// The `UserProfileId` of the DataZone user the domain holds for that principal, or
    /// `None` when the domain holds no profile for it — in which case the principal is no
    /// DataZone user of that domain.
    pub user_profile_id: Option<String>,
    /// The ARN of the IAM principal the domain holds that profile FOR, which is the spelling
    /// a stored record names the user by when it names it by an ARN. The same value as
    /// [`Self::principal_arn`] for a credential that IS that principal, and the ROLE's ARN for
    /// a session of a role ([`session_profile`]).
    pub identity_arn: Option<String>,
}

impl Requester {
    /// Whether `identifier` — a `UserIdentifier` a stored record names a user by — names THIS
    /// requester.
    ///
    /// `UserIdentifier` spells one DataZone user three ways: the profile's own id, the
    /// principal's ARN and a bare principal name
    /// (`smithy_query(query="shape", shape="UserIdentifier")`), and a record keeps the
    /// spelling it was written with, so every spelling this request resolves to is compared
    /// and one member is recognised however it was recorded.
    #[must_use]
    pub fn names(&self, identifier: &str) -> bool {
        let named = |spelling: Option<&String>| spelling.is_some_and(|value| value == identifier);
        identifier == self.principal_arn
            || named(self.user_profile_id.as_ref())
            || named(self.identity_arn.as_ref())
    }
}

/// The ARN of the IAM principal the request's credential belongs to.
///
/// One resolution of that key id — the one `sts:GetCallerIdentity` answers the same request
/// with — so the principal this service decides ownership for is the principal the caller
/// reads as itself. A session whose expiry the clock has passed resolves to the long-term
/// identity instead: the same call materialises that expiry, which is a write the clock
/// already owed.
///
/// An engine carrying no session registry at all (a router that mounts this service without
/// the token service) can hold no session, so the only identity a request can present there
/// is the one its long-term key resolves to. Call it with NO store guard of this service
/// held: it takes the locks of the stores that own the answer.
pub fn caller_principal_arn<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> String {
    let access_key_id = ::emulator_server::extract_akid(&ctx.parts().headers);
    let long_term = {
        let iam = sts_state::iam_state(engine);
        let guard = iam.as_ref().map(|iam| iam.lock());
        sts_state::long_term_identity(guard.as_deref(), &access_key_id)
    };
    let Some(registry) = sts_state::service_state(engine) else {
        return long_term.arn;
    };
    let resolved = sts_state::resolve_request_caller(
        &mut registry.lock(),
        &access_key_id,
        SystemTime::now(),
        ctx.credential_store(),
        long_term.clone(),
    )
    .map(|caller| caller.identity);
    resolved.unwrap_or(long_term).arn
}

/// The IAM identity a request's credential ACTS AS, in the spelling a DataZone user profile
/// is held under: the ROLE behind an assumed-role session, and the principal itself
/// otherwise.
///
/// A role is never acted as directly — a client that assumes one calls with a SESSION of it,
/// whose ARN names no IAM principal a profile is held for — so the DataZone user such a call
/// is attributed to is the user of the role behind it, exactly as a session is resolved to an
/// existing profile ([`session_profile`]). The role is addressed by the ARN the account holds
/// it under, read from IAM's own record so a role held under a PATH is named the way IAM
/// names it; an emulator with no IAM mounted to ask names the role of this account that the
/// session's role name stands for.
///
/// Call it with NO store guard of this service held: it takes the locks of the stores that
/// own the answer ([`caller_principal_arn`]).
pub fn acting_identity_arn<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> String {
    acting_identity_of(engine, caller_principal_arn(engine, ctx))
}

/// [`acting_identity_arn`] for a handler that has already resolved the principal its
/// credential names ([`caller_principal_arn`]), so one call resolves the caller once and both
/// questions about it — what it may do, and which DataZone user it acts as — are answered
/// from that one answer.
pub fn acting_identity_of<Eng: Send + Sync + 'static>(
    engine: &Eng,
    principal_arn: String,
) -> String {
    let Some(role) = ::service_common::iam_role::assumed_role_session_role_name(&principal_arn)
    else {
        return principal_arn;
    };
    let held = iam_state::service_state(engine)
        .and_then(|iam| session_role_arn(&iam.lock(), &principal_arn));
    held.unwrap_or_else(|| super::user_profile_principal_arn(Some(super::USER_TYPE_IAM_ROLE), role))
}

/// The ARN the account's IAM holds the ROLE behind an assumed-role session under, read from
/// IAM's own record.
///
/// The ONE reading this crate makes of that question, taken both by the gate that decides what
/// a request may do — "the temporary security credentials … have the permissions of the role"
/// (`AssumeRole`), and the role is addressed by the ARN the account holds it under, which
/// carries its PATH where the session ARN does not — and by the attribution path that resolves
/// which DataZone user such a call acts as ([`acting_identity_of`]), so the two cannot disagree
/// about which principal a session speaks for.
///
/// `None` when the value names no assumed-role session of this account, and when the account
/// holds no role under the name one names. Takes the IAM store the caller already holds.
pub fn session_role_arn(
    store: &iam_state::ComAmazonawsIamAwsidentitymanagementv20100508State,
    principal_arn: &str,
) -> Option<String> {
    let role = ::service_common::iam_role::assumed_role_session_role_name(principal_arn)?;
    store
        .roles
        .get(&iam_state::name_key(role))
        .map(|held| held.arn.clone())
}

impl ComAmazonawsDatazoneDatazoneState {
    /// The `UserProfileId` of the DataZone user a call the IAM principal `identity_arn` makes
    /// inside the domain `domain_id` is ATTRIBUTED to, materialising the domain's implicit
    /// profile for that principal when it holds none yet.
    ///
    /// A DataZone user profile for an IAM principal is implicit: the service holds one for
    /// every principal that has acted in the domain, created when the principal first does
    /// rather than by an explicit `CreateUserProfile` call. So the principal acting here is
    /// resolved to the profile the domain already holds for it ([`Domain::user_profile`],
    /// which reaches it however a later request spells the identity), and a principal the
    /// domain holds none for is registered one now — the same record `CreateUserProfile`
    /// would store for that identity ([`Self::register_user_profile`]): type `IAM`,
    /// `ACTIVATED`, a minted `UserProfileId`, and the principal's own ARN under the details
    /// union's `iam` member. The id it answers is what every member naming the DataZone user
    /// who performed the call carries, and what `GetUserProfile` then resolves for that ARN.
    ///
    /// Called by a handler that is about to RECORD the caller as the actor, so nothing is
    /// registered for a call that is refused. A domain this store no longer holds, and one
    /// already holding [`MAX_USER_PROFILES_PER_DOMAIN`] profiles — the bound every
    /// registration site keeps, so a create loop naming a new principal each time cannot grow
    /// the emulator's heap without limit — register nothing, and the call is attributed to
    /// the user the domain holds for this emulator's own published credential
    /// ([`super::caller_user_id`]), the profile every domain carries from the instant it
    /// exists.
    pub fn acting_user_id(&mut self, domain_id: &str, identity_arn: &str, now: i64) -> String {
        let Some(domain) = self.domains.get(domain_id) else {
            return super::caller_user_id();
        };
        if let Some(profile) = domain.user_profile(identity_arn, None, None) {
            return profile.id.clone();
        }
        if domain.user_profiles.len() >= MAX_USER_PROFILES_PER_DOMAIN {
            return super::caller_user_id();
        }
        self.register_user_profile(domain_id, identity_arn, None, None, now)
            .map_or_else(super::caller_user_id, |profile| profile.id.clone())
    }

    /// The user profiles a NEW domain is created holding, and the `UserProfileId` of the user
    /// that CREATED it.
    ///
    /// A domain's creator has acted in it — it brought it into being — so the domain holds its
    /// implicit profile from the instant it exists, which is what lets `GetUserProfile` answer
    /// for the creating principal and the root domain unit record a user that resolves. Beside
    /// it stands the profile of the user this emulator's own published credential speaks for
    /// ([`super::caller_user_profile`]), which every domain carries; a domain whose creator IS
    /// that principal holds the one profile, since a domain holds ONE profile per identity.
    pub fn created_domain_user_profiles(
        &mut self,
        domain_id: &str,
        identity_arn: &str,
        now: i64,
    ) -> (::std::collections::BTreeMap<String, UserProfile>, String) {
        let (ambient_key, ambient) = super::caller_user_profile(domain_id);
        let creator_key = super::user_profile_key(identity_arn, None);
        let mut profiles = ::std::collections::BTreeMap::from([(ambient_key.clone(), ambient)]);
        if creator_key == ambient_key {
            return (profiles, super::caller_user_id());
        }
        let profile = super::user_profile_record(
            self.mint_user_profile_id(now),
            domain_id,
            identity_arn,
            None,
            None,
        );
        let created_by = profile.id.clone();
        profiles.insert(creator_key, profile);
        (profiles, created_by)
    }
}

/// The identity `principal_arn` speaks for IN `domain`: the principal itself, plus the
/// DataZone user the domain holds a profile for it under, when it holds one.
///
/// The profile is looked up through the domain's own accessor
/// ([`Domain::user_profile`]), so the user this resolves to is the very user
/// `GetUserProfile` answers for that identity — and, for an assumed-role session, the user
/// the domain holds for the ROLE behind it ([`session_profile`]).
#[must_use]
pub fn requester(domain: &Domain, principal_arn: &str) -> Requester {
    let profile = domain
        .user_profile(principal_arn, None, None)
        .or_else(|| session_profile(domain, principal_arn));
    Requester {
        principal_arn: principal_arn.to_string(),
        user_profile_id: profile.map(|profile| profile.id.clone()),
        identity_arn: profile
            .and_then(super::user_profile_principal)
            .map(|(arn, _)| arn.to_string()),
    }
}

/// The user profile an ASSUMED-ROLE SESSION speaks for in `domain`, when the credential is
/// such a session and the domain holds a profile for the identity behind it.
///
/// "The temporary security credentials … have the permissions of the role" (`AssumeRole`), and
/// a role is never acted as directly: a client that assumes a role calls with a session of it,
/// whose ARN is `arn:<partition>:sts::<account>:assumed-role/<role name>/<session name>`
/// (`service_common::iam_role::assumed_role_session_arn`) and names no IAM principal a profile
/// is created for. The DataZone user such a call speaks for is therefore the user the domain
/// holds for the identity BEHIND the session: the profile created for that very session name
/// when the domain holds one (`IAM_ROLE_SESSION`), else the one created for the role itself
/// (`IAM_ROLE`) — the two `userType`s a role's profile is created under
/// (`smithy_query(query="shape", shape="UserType")`).
///
/// A walk over a map bounded by [`super::MAX_USER_PROFILES_PER_DOMAIN`], the trade every
/// lookup in this store makes.
#[must_use]
fn session_profile<'domain>(
    domain: &'domain Domain,
    principal_arn: &str,
) -> Option<&'domain UserProfile> {
    let role = ::service_common::iam_role::assumed_role_session_role_name(principal_arn)?;
    let session = ::service_common::iam_role::assumed_role_session_name(principal_arn);
    let held_for = |session_name: Option<&str>| {
        domain.user_profiles.values().find(|profile| {
            super::user_profile_principal(profile).is_some_and(|(arn, held)| {
                held == session_name && ::service_common::iam_role::role_name(arn) == Some(role)
            })
        })
    };
    held_for(session).or_else(|| held_for(None))
}

impl ComAmazonawsDatazoneDatazoneState {
    /// Whether the project DESIGNATION layer refuses `principal_arn` a mutation of the project
    /// `project_identifier` held by the domain `domain_identifier`.
    ///
    /// A project-scoped mutation is decided by the caller's DESIGNATION in that project on top
    /// of the IAM decision taken in front of the service: a project's own record — its
    /// attributes and its existence — is the project OWNER's to change
    /// ([`Project::is_owned_by`]), so a principal that holds no designation in the project, or
    /// one whose designation is not the owner's, is refused and nothing is written. The
    /// refusal is the denial every domain-scoped operation of this service words through
    /// [`super::not_permitted_message`].
    ///
    /// A project the domain does not hold is refused NOTHING here: that is the addressed
    /// resource's own miss, which the operation reports itself. Asked in ONE place so every
    /// operation that mutates a project record asks the same question of the same state.
    #[must_use]
    pub fn project_mutation_denied(
        &self,
        domain_identifier: &str,
        project_identifier: &str,
        principal_arn: &str,
    ) -> bool {
        self.domains
            .get(domain_identifier)
            .and_then(|domain| {
                domain
                    .projects
                    .get(project_identifier)
                    .map(|project| (domain, project))
            })
            .is_some_and(|(domain, project)| {
                !project.is_owned_by(&requester(domain, principal_arn))
            })
    }
}

impl Project {
    /// Whether `requester` OWNS this project.
    ///
    /// Two ways a DataZone user owns one, which is why this is asked in one place: it
    /// CREATED the project — a project records "the Amazon DataZone user who created the
    /// project" (smithy_query operation="CreateProject"), and that user is the project's
    /// owner — or it holds the owner designation among the project's members
    /// ([`DESIGNATION_PROJECT_OWNER`]), the designation `CreateProjectMembership` grants
    /// ownership with.
    ///
    /// A membership names its user by whatever `UserIdentifier` the request carried — a
    /// `UserProfileId` or the IAM principal's own ARN (smithy_query shape="UserIdentifier")
    /// — so every spelling of the requester is compared against it ([`Requester::names`]), and
    /// one member is recognised however it was added.
    #[must_use]
    pub fn is_owned_by(&self, requester: &Requester) -> bool {
        if requester
            .user_profile_id
            .as_ref()
            .is_some_and(|id| *id == self.created_by)
        {
            return true;
        }
        self.memberships.values().any(|membership| {
            membership.kind == MemberKind::User
                && membership.designation == DESIGNATION_PROJECT_OWNER
                && requester.names(&membership.identifier)
        })
    }
}
