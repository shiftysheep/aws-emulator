// SPDX-License-Identifier: CC0-1.0

//! The user accounts (agents) of an instance: the record `CreateUser` writes, the projection
//! `DescribeUser` reports, and the rule the identity members of a create are held to.
//!
//! One concern, so one file. The store hangs off the instance the users belong to, the same
//! way every other resource inside an instance is kept, so an instance's delete drops its
//! users with it.
//!
//! A user names the routing profile it takes contacts under and the security profiles it is
//! granted, both of them resources of the SAME instance, so a create may only name ones that
//! instance really holds. Which identity members a create may carry follows the instance's
//! own identity-management type rather than the request
//! (`smithy_query(query="operation",operation="CreateUser")` documents the three statements
//! [`identity_member_refusal`] applies), which is why that rule lives beside the record and
//! reads the stored instance.

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{
    AfterContactWorkConfigPerChannel, AutoAcceptConfig, PersistentConnectionConfig,
    PhoneNumberConfig, User, UserIdentityInfo, UserPhoneConfig, UserSummary,
    VoiceEnhancementConfig,
};

use super::{tags_out, to_date_time, InstanceRecord};

/// How many users one instance holds before `CreateUser` refuses with the modelled
/// `LimitExceededException` ([`super::limit_exceeded`] states that refusal's one sentence). The
/// emulator's own bound on the store, for the reason [`super::INSTANCE_QUOTA`] gives; released
/// by deleting the instance.
pub const USERS_PER_INSTANCE_QUOTA: usize = 1_000;

/// The page size `ListUsers` cuts when the caller sends no `MaxResults`: the value its own
/// page-size member documents
/// (`smithy_query(query="doc",shape="ListUsersRequest",member="MaxResults")` -> "The maximum
/// number of results to return per page. The default MaxResult size is 100.").
pub const LIST_USERS_DEFAULT_PAGE_SIZE: usize = 100;

/// The segment a user's ARN adds to its instance's own: AWS publishes a Connect user as
/// `arn:…:instance/<InstanceId>/agent/<UserId>` — the resource is the AGENT behind the user
/// account, which is the word the ARN carries.
pub const USER_SEGMENT: &str = "agent";

/// The `DirectoryType` of an instance whose users Connect itself manages, from
/// `com.amazonaws.connect#DirectoryType`
/// (`smithy_query(query="shape",shape="DirectoryType")` -> CONNECT_MANAGED,
/// EXISTING_DIRECTORY, SAML): the type whose users carry a password of their own.
pub const IDENTITY_MANAGEMENT_CONNECT_MANAGED: &str = "CONNECT_MANAGED";

/// The `DirectoryType` of an instance whose users sign in through an external identity
/// provider, from the same enum: the type that manages the identity itself, so neither a
/// directory identifier nor an email address is Connect's to take.
pub const IDENTITY_MANAGEMENT_SAML: &str = "SAML";

/// Why the identity members a user create carried are not the ones its instance admits.
///
/// Two refusal classes, because the two faults are different: a member the operation cannot
/// act without and the request did not carry, and a member the request carried that this
/// identity-management type does not admit at all. The handler words each of them in the
/// sentence this service states for that class, so the rule itself is stated once here and
/// nothing about the wording lives beside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityMemberRefusal {
    /// The named member has to be carried for this instance and the request did not carry it.
    Missing(&'static str),
    /// The named member was carried and this instance's identity-management type does not
    /// admit it.
    NotAdmitted(&'static str),
}

/// Which identity member of a user create the instance's `identity_management_type` does not
/// admit, or `None` when the request carries exactly the ones it does.
///
/// The three statements the model documents for this operation, applied in the order the
/// members are declared
/// (`smithy_query(query="doc",shape="CreateUserRequest",member="Password")` -> "A password is
/// required if you are using Amazon Connect for identity management. Otherwise, it is an error
/// to include a password.";
/// `smithy_query(query="doc",shape="CreateUserRequest",member="DirectoryUserId")` -> "If you
/// are using SAML for identity management and include this parameter, an error is returned.";
/// `smithy_query(query="doc",shape="UserIdentityInfo",member="Email")` -> "If you are using
/// SAML for identity management and include this parameter, an error is returned."):
///
/// * a Connect-managed instance's user carries a password, and only such an instance's does;
/// * an instance that federates through SAML manages the identity itself, so neither the
///   directory identifier nor the email address is Connect's to take.
///
/// The decision is made from the STORED instance, never from the request, so the same
/// request is admitted or refused by which instance it addresses.
#[must_use]
pub fn identity_member_refusal(
    identity_management_type: &str,
    password: Option<&str>,
    directory_user_id: Option<&str>,
    email: Option<&str>,
) -> Option<IdentityMemberRefusal> {
    let connect_managed = identity_management_type == IDENTITY_MANAGEMENT_CONNECT_MANAGED;
    match (connect_managed, password) {
        (true, None) => return Some(IdentityMemberRefusal::Missing("Password")),
        (false, Some(_)) => return Some(IdentityMemberRefusal::NotAdmitted("Password")),
        _ => {}
    }
    if identity_management_type == IDENTITY_MANAGEMENT_SAML {
        if directory_user_id.is_some() {
            return Some(IdentityMemberRefusal::NotAdmitted("DirectoryUserId"));
        }
        if email.is_some() {
            return Some(IdentityMemberRefusal::NotAdmitted("Email"));
        }
    }
    None
}

/// One stored user account, inside its instance.
///
/// The `Password` a Connect-managed instance's create carries is deliberately NOT a member:
/// no operation of this service reports it back, so the store keeps no copy of a secret it
/// would never answer with. Whether a password was carried is already decided before the
/// record is built ([`identity_member_refusal`]).
#[derive(Debug, Clone)]
pub struct UserRecord {
    /// `UserId`: this user's identifier, and this record's key in the instance.
    pub id: String,
    /// `UserArn`: the instance's own ARN plus the agent segment and this identifier.
    pub arn: String,
    /// `Username`: unique within the instance, which is what makes a same-name create a
    /// duplicate.
    pub username: String,
    /// The identity the user signs in with, as created.
    pub identity_info: Option<UserIdentityInfo>,
    /// The phone settings the user works contacts with, as created.
    pub phone_config: Option<UserPhoneConfig>,
    /// The identifier of this user in the directory used for identity management, as created.
    pub directory_user_id: Option<String>,
    /// The security profiles the user is granted: identifiers of profiles of the SAME
    /// instance.
    pub security_profile_ids: Vec<String>,
    /// The routing profile the user takes contacts under: a profile of the same instance.
    pub routing_profile_id: String,
    /// The hierarchy group the user belongs to, when the create named one.
    pub hierarchy_group_id: Option<String>,
    /// The per-channel auto-accept settings, as created.
    pub auto_accept_configs: Option<Vec<AutoAcceptConfig>>,
    /// The per-channel after-contact-work settings, as created.
    pub after_contact_work_configs: Option<Vec<AfterContactWorkConfigPerChannel>>,
    /// The per-channel phone-number settings, as created.
    pub phone_number_configs: Option<Vec<PhoneNumberConfig>>,
    /// The per-channel persistent-connection settings, as created.
    pub persistent_connection_configs: Option<Vec<PersistentConnectionConfig>>,
    /// The per-channel voice-enhancement settings, as created.
    pub voice_enhancement_configs: Option<Vec<VoiceEnhancementConfig>>,
    pub tags: BTreeMap<String, String>,
    pub last_modified_time: SystemTime,
    pub last_modified_region: String,
    /// The contacts this agent has dismissed from their Contact Control Panel, keyed by
    /// contact id with the instant each one was cleared at — what `DismissUserContact`
    /// records, and what tells a contact this panel no longer shows from one it still does
    /// (see [`super::user_contacts`]). Bounded by
    /// [`super::DISMISSED_CONTACTS_PER_USER`].
    pub dismissed_contacts: BTreeMap<String, SystemTime>,
}

impl UserRecord {
    /// The modelled `User` shape `DescribeUser` returns for this record.
    ///
    /// Every member is the one the create stored, so a read can never report a configuration
    /// the user does not hold. A channel-configuration list the create did not carry is
    /// reported not at all rather than as an empty list — the form a caller tells "none" from
    /// "an empty one" by — and `Tags` follows the same rule through [`tags_out`], which is
    /// also the only form the modelled `TagMap` (length 1..50) can take.
    #[must_use]
    pub fn to_user(&self) -> User {
        User {
            id: Some(self.id.clone()),
            arn: Some(self.arn.clone()),
            username: Some(self.username.clone()),
            identity_info: self.identity_info.clone(),
            phone_config: self.phone_config.clone(),
            directory_user_id: self.directory_user_id.clone(),
            security_profile_ids: Some(self.security_profile_ids.clone()),
            routing_profile_id: Some(self.routing_profile_id.clone()),
            hierarchy_group_id: self.hierarchy_group_id.clone(),
            tags: tags_out(&self.tags),
            auto_accept_configs: self.auto_accept_configs.clone(),
            after_contact_work_configs: self.after_contact_work_configs.clone(),
            phone_number_configs: self.phone_number_configs.clone(),
            persistent_connection_configs: self.persistent_connection_configs.clone(),
            voice_enhancement_configs: self.voice_enhancement_configs.clone(),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            last_modified_region: Some(self.last_modified_region.clone()),
        }
    }

    /// The modelled `UserSummary` a listing of this instance's users reports for this record.
    ///
    /// The summary is the same stored record [`UserRecord::to_user`] projects, cut down to the
    /// five members the summary shape declares
    /// (`smithy_query(query="shape",shape="UserSummary")` -> Id, Arn, Username,
    /// LastModifiedTime, LastModifiedRegion), so a listing and the read behind it can never
    /// disagree about a user they both report.
    #[must_use]
    pub fn to_summary(&self) -> UserSummary {
        UserSummary {
            id: Some(self.id.clone()),
            arn: Some(self.arn.clone()),
            username: Some(self.username.clone()),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            last_modified_region: Some(self.last_modified_region.clone()),
        }
    }
}

impl InstanceRecord {
    /// The id of this instance's user called `username`, if it has one. A user name is unique
    /// within its instance, which is what makes a same-name create a duplicate.
    #[must_use]
    pub fn user_id_named(&self, username: &str) -> Option<&str> {
        self.users
            .values()
            .find(|user| user.username == username)
            .map(|user| user.id.as_str())
    }

    /// The ARN a user of this instance carries: the instance's own ARN plus the agent segment
    /// and the user's identifier.
    #[must_use]
    pub fn user_arn(&self, user_id: &str) -> String {
        format!("{}/{USER_SEGMENT}/{user_id}", self.arn)
    }

    /// Whether this instance holds a security profile for every identifier of
    /// `security_profile_ids`.
    ///
    /// A user's security profiles are the INSTANCE's security profiles, so a user may only be
    /// granted ones that exist: one read for every entry the request listed, so the create
    /// cannot accept a reference a later read of the user would not resolve.
    #[must_use]
    pub fn holds_every_security_profile<'ids>(
        &self,
        security_profile_ids: impl IntoIterator<Item = &'ids str>,
    ) -> bool {
        security_profile_ids
            .into_iter()
            .all(|id| self.security_profiles.contains_key(id))
    }

    /// How many of this instance's users take their contacts under the routing profile
    /// `routing_profile_id` — the count a read of that profile reports, derived from the users
    /// the instance holds rather than kept beside the profile, so the two can never disagree.
    #[must_use]
    pub fn users_of_routing_profile(&self, routing_profile_id: &str) -> usize {
        self.users
            .values()
            .filter(|user| user.routing_profile_id == routing_profile_id)
            .count()
    }
}
