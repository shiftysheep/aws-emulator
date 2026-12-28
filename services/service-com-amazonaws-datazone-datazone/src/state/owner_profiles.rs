// SPDX-License-Identifier: CC0-1.0

//! WHO an entity owner is: the DataZone profile an ownership change resolves the
//! principal it names to, and the unique id an IAM principal's profile reports for that
//! principal.
//!
//! An ownership call names a principal the way a client knows it — an IAM ARN, a principal
//! name or an id — while every reader reports an owner by the id of the DataZone PROFILE
//! behind it (`OwnerUserPropertiesOutput$userId`, "The ID of the owner user"). This module
//! holds that one resolution, so the write that records an owner, the write that revokes
//! one and the readers that report them cannot disagree about who the owner is.
//!
//! A concern of its own, so it lives in its own module beside `state.rs`; everything it
//! declares is re-exported there, so a handler reaches it as `crate::state::…` like the
//! rest of the store.

use super::{
    created_user_profile_status, user_profile_details, user_profile_key, user_profile_type,
    ComAmazonawsDatazoneDatazoneState, Domain, DomainUnitOwner, UserProfile,
    MAX_USER_PROFILES_PER_DOMAIN,
};

/// The prefix AWS gives an IAM ROLE's unique id, from IAM's "unique identifier prefixes"
/// table — the same prefix the account's own IAM store mints a role's `RoleId` with.
const ROLE_UNIQUE_ID_PREFIX: &str = "AROA";

/// The prefix AWS gives an IAM USER's unique id, from that same table, which is also what
/// an ARN naming neither a role nor a role session is read as: a user.
const USER_UNIQUE_ID_PREFIX: &str = "AIDA";

/// The ARN resource entity types whose principal is a ROLE rather than a user: a role
/// itself, and a session assumed from one. Both forms AWS writes a resource in —
/// `<type>/<id>` and `<type>:<id>` — end the type, which is why the type is read through
/// `service_common::arn` rather than split here.
const ROLE_ENTITIES: [&str; 2] = ["role", "assumed-role"];

/// The unique id of the IAM principal `arn` names — "The principal ID as part of the IAM
/// user profile details" (smithy_query shape="IamUserProfileDetails" member="principalId").
///
/// An IAM principal's unique id is a four-character type prefix (`AROA` for a role, `AIDA`
/// for a user) plus 17 characters of AWS's uppercase-and-digit alphabet, and it identifies
/// the PRINCIPAL rather than the call that asked about it. Derived from the ARN through the
/// one seed-to-unique-id mapping this tree has
/// ([`::service_common::caller_principal::aws_unique_id`], the same one the token service
/// mints a session principal's id with), so the id a profile reports is a function of the
/// principal it is for: the same on every read and across restarts, different for two
/// different principals, and never dependent on when it was asked for.
pub fn iam_principal_unique_id(arn: &str) -> String {
    // The resource field says which kind of principal it is, read through the tree's one
    // ARN parse (`service_common::arn`) so no second split of an ARN lives here. Text that
    // is no resource ARN names no type, and a principal addressed by NAME is a user.
    let prefix = match ::service_common::arn::resource_type(arn) {
        Some(entity) if ROLE_ENTITIES.contains(&entity) => ROLE_UNIQUE_ID_PREFIX,
        _ => USER_UNIQUE_ID_PREFIX,
    };
    ::service_common::caller_principal::aws_unique_id(prefix, arn)
}

/// The `ValidationException` message an ownership grant for a principal the entity ALREADY
/// has as an owner is refused with.
///
/// Recorded behaviour, and fixed text: an entity's owners are a set, and the refusal says
/// only that the owner is already in it — nothing about which principal, which entity or
/// which caller.
pub const OWNER_ALREADY_EXISTS_MESSAGE: &str = "Owner already exists";

/// The `ValidationException` message a revoke naming a principal the entity does NOT have as
/// an owner is refused with.
///
/// Recorded behaviour, and fixed text: `DataZoneEntityType` declares one member,
/// `DOMAIN_UNIT` (smithy_query shape="DataZoneEntityType"), so the entity the owner list
/// belongs to is always a domain unit and the message names no identifier.
pub const OWNER_NOT_PRESENT_MESSAGE: &str =
    "The owner is not present in the list of owners associated with the domain unit.";

/// The `ValidationException` message a ROOT domain unit owner handover naming a principal
/// that does not own that unit is refused with (`UpdateRootDomainUnitOwner$currentOwner`,
/// "The current owner of the root domain unit").
///
/// Recorded behaviour, and fixed text: the handover names the ownership it hands over, and
/// the refusal says only that there is no such owner — nothing about which principal, which
/// domain or which caller. A different refusal from [`OWNER_NOT_PRESENT_MESSAGE`] because
/// the recorded service words these two differently.
pub const OWNER_DOES_NOT_EXIST_MESSAGE: &str = "Owner does not exist";

/// Why an ownership change could not be resolved to the DataZone user it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OwnerProfileRefusal {
    /// The domain holds no profile for that user and cannot register another: it already
    /// holds [`MAX_USER_PROFILES_PER_DOMAIN`].
    UserProfileLimitReached,
    /// The domain is no longer stored — the caller's own lookup of it raced a delete.
    DomainGone,
}

/// The owner `owner` names as an entity STORES it, read from `domain` and writing nothing:
/// a `user` owner carries the `UserProfileId` of the DataZone user behind the principal the
/// request named, however that principal was spelled (an IAM ARN, a principal name, or the
/// profile's own id — every alternative of `UserIdentifier`).
///
/// `None` when the domain holds no profile for that user: such a principal is no DataZone
/// user of the domain, so no entity of the domain can have it as an owner.
///
/// A `group` owner carries the identifier as named. A group's DataZone record is a GROUP
/// profile, which nothing in this store writes yet (`CreateGroupProfile` is still a
/// scaffold), so there is no id to resolve one to and the identifier is what the entity
/// records.
pub fn stored_owner(domain: &Domain, owner: &DomainUnitOwner) -> Option<DomainUnitOwner> {
    match owner {
        DomainUnitOwner::User(identifier) => Some(DomainUnitOwner::User(
            domain.user_profile(identifier, None, None)?.id.clone(),
        )),
        DomainUnitOwner::Group(identifier) => Some(DomainUnitOwner::Group(identifier.clone())),
    }
}

impl ComAmazonawsDatazoneDatazoneState {
    /// [`stored_owner`] against the domain `domain_id`, for a caller that resolves an owner
    /// without registering anything (`RemoveEntityOwner`, which revokes an ownership the
    /// entity already records).
    pub fn stored_owner_of(
        &self,
        domain_id: &str,
        owner: &DomainUnitOwner,
    ) -> Option<DomainUnitOwner> {
        stored_owner(self.domains.get(domain_id)?, owner)
    }

    /// The owner `owner` names as an entity stores it, REGISTERING the DataZone user behind
    /// the principal when the domain holds no profile for it
    /// ([`Self::register_user_profile`]).
    ///
    /// Granting a principal ownership of an entity makes it a user of the domain, so the
    /// domain holds a profile for it from then on and `GetUserProfile` answers for it — the
    /// same record `CreateUserProfile` would have stored for that identity. The ownership
    /// call names no session: `OwnerUserProperties` carries only the `userIdentifier`
    /// (smithy_query shape="OwnerUserProperties").
    ///
    /// A principal the domain ALREADY holds a profile for is resolved to that profile and
    /// nothing is written, so this registers a profile only for a principal that is no user
    /// of the domain yet.
    pub fn owner_with_registered_profile(
        &mut self,
        domain_id: &str,
        owner: &DomainUnitOwner,
        now: i64,
    ) -> Result<DomainUnitOwner, OwnerProfileRefusal> {
        let identifier = match owner {
            DomainUnitOwner::Group(identifier) => {
                return Ok(DomainUnitOwner::Group(identifier.clone()))
            }
            DomainUnitOwner::User(identifier) => identifier.clone(),
        };
        let domain = self
            .domains
            .get(domain_id)
            .ok_or(OwnerProfileRefusal::DomainGone)?;
        if let Some(resolved) = stored_owner(domain, owner) {
            return Ok(resolved);
        }
        // The store is bounded, so an add loop naming a new principal each time cannot grow
        // the emulator's heap without limit.
        if domain.user_profiles.len() >= MAX_USER_PROFILES_PER_DOMAIN {
            return Err(OwnerProfileRefusal::UserProfileLimitReached);
        }

        let id = self
            .register_user_profile(domain_id, &identifier, None, None, now)
            .ok_or(OwnerProfileRefusal::DomainGone)?
            .id
            .clone();
        Ok(DomainUnitOwner::User(id))
    }

    /// Register the user profile a domain holds for one identity, minting its
    /// `UserProfileId` and answering the stored record.
    ///
    /// The ONE place that decides what a stored profile looks like — its id, the type the
    /// request's `userType` and identifier imply, the status a created profile of that type
    /// holds and the details it reports — so the profile `CreateUserProfile` stores and the
    /// profile an ownership grant registers are the same record and cannot drift apart.
    ///
    /// The caller decides WHETHER to register: it has already found that the domain holds no
    /// profile for this identity and that it is under [`MAX_USER_PROFILES_PER_DOMAIN`].
    /// `None` only when the domain is no longer stored.
    pub fn register_user_profile(
        &mut self,
        domain_id: &str,
        user_identifier: &str,
        session_name: Option<&str>,
        user_type: Option<&str>,
        now: i64,
    ) -> Option<&UserProfile> {
        let id = self.mint_user_profile_id(now);
        let profile = user_profile_record(id, domain_id, user_identifier, session_name, user_type);
        let key = user_profile_key(user_identifier, session_name);
        let profiles = &mut self.domains.get_mut(domain_id)?.user_profiles;
        profiles.insert(key.clone(), profile);
        profiles.get(&key)
    }
}

/// One stored user profile's RECORD, under the id it was minted: the type the `userType` and
/// the identifier imply, the status a created profile of that type holds, and the details it
/// reports.
///
/// The one shaping of that record, shared by every site that stores one — the create that
/// `CreateUserProfile` performs, the registration an ownership grant makes, and the implicit
/// profile a domain holds for a principal that ACTS in it — so a profile is the same record
/// however it came to be there.
#[must_use]
pub fn user_profile_record(
    id: String,
    domain_id: &str,
    user_identifier: &str,
    session_name: Option<&str>,
    user_type: Option<&str>,
) -> UserProfile {
    let profile_type = user_profile_type(user_type, user_identifier);
    UserProfile {
        id,
        domain_id: domain_id.to_string(),
        user_identifier: user_identifier.to_string(),
        session_name: session_name.map(str::to_string),
        profile_type: profile_type.to_string(),
        status: created_user_profile_status(profile_type).to_string(),
        details: user_profile_details(profile_type, user_type, user_identifier, session_name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An IAM principal's unique id is a function of the principal: the prefix its ARN's
    /// entity names, 17 more characters of AWS's alphabet, and the same answer every time.
    #[test]
    fn a_principal_id_is_derived_from_the_arn_it_names() {
        for (arn, prefix) in [
            ("arn:aws:iam::000000000000:role/DataZoneOwner", "AROA"),
            ("arn:aws:iam::000000000000:role/service-role/Nested", "AROA"),
            ("arn:aws:sts::000000000000:assumed-role/Reader/one", "AROA"),
            ("arn:aws:iam::000000000000:user/analyst", "AIDA"),
            ("arn:aws:iam::000000000000:root", "AIDA"),
            // Not an ARN at all: a principal addressed by name is a user.
            ("data_steward+42", "AIDA"),
        ] {
            let id = iam_principal_unique_id(arn);
            assert!(
                id.starts_with(prefix),
                "case {arn:?}: expected the {prefix} prefix, got {id:?}"
            );
            assert_eq!(
                id.chars().count(),
                21,
                "case {arn:?}: expected an AWS unique id's 21 characters, got {id:?}"
            );
            assert!(
                id.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()),
                "case {arn:?}: expected AWS's uppercase-and-digit alphabet, got {id:?}"
            );
            assert_eq!(
                id,
                iam_principal_unique_id(arn),
                "case {arn:?}: expected the same id on a second read, got {id:?}"
            );
        }
        assert_ne!(
            iam_principal_unique_id("arn:aws:iam::000000000000:role/One"),
            iam_principal_unique_id("arn:aws:iam::000000000000:role/Two"),
            "two different principals must not share one unique id"
        );
    }
}
