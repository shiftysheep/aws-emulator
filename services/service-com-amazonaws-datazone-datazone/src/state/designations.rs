// SPDX-License-Identifier: CC0-1.0

//! Designations: the named role a domain holds, the Cedar policy that says what its holders
//! may do, and the view every operation that reports one renders it with.
//!
//! A designation belongs to a DOMAIN and is addressed with the domain alone
//! (`/v2/domains/{domainIdentifier}/designations/{identifier}`, smithy_query
//! operation="GetDesignation"), so the records are kept in one per-domain map keyed by that
//! `DesignationId` and go with the domain when it is deleted. A project membership then names
//! the designation a member holds ([`super::Membership::designation`]).
//!
//! `DesignationType` is MANAGED | USER_CREATED (smithy_query shape="DesignationType"), and the
//! two differ in WHO made the designation: a MANAGED one is "System-defined", a USER_CREATED
//! one is "Created by a user via the CreateDesignation API". So every designation this store
//! holds is USER_CREATED — nothing else can put one there — and neither member is a creation
//! step, so a created designation is settled at once and owes the clock no transition.

use super::{date_time, name_conflict_message, Domain};
use std::str::FromStr;

/// The `DesignationType` members (model enum `com.amazonaws.datazone#DesignationType`:
/// MANAGED | USER_CREATED).
///
/// [`DESIGNATION_TYPE_USER_CREATED`] is the type of every designation a caller creates, and
/// [`DESIGNATION_TYPE_MANAGED`] the type of the system-defined ones, which no operation this
/// service models creates, modifies or deletes.
pub const DESIGNATION_TYPE_MANAGED: &str = "MANAGED";
pub const DESIGNATION_TYPE_USER_CREATED: &str = "USER_CREATED";

/// Whether a designation whose create said nothing about deletion protection has it.
///
/// The model puts `@default(true)` on `CreateDesignationInput::deletionProtection`
/// (smithy_query query="operation" operation="CreateDesignation"), so a request that omits
/// the member asks for a protected designation. Declared here beside the stored member so the
/// create and the reports of it cannot read the default differently.
pub const DESIGNATION_DELETION_PROTECTION_DEFAULT: bool = true;

/// How many designations this emulator stores in ONE domain.
///
/// A CHOSEN ceiling, not a published quota: `CreateDesignation` is a caller-driven growth
/// site, so the per-domain map has to be bounded or a create loop grows the emulator's heap
/// without limit. The refusal past it is the `ServiceQuotaExceededException` the operation
/// already models.
pub const MAX_DESIGNATIONS_PER_DOMAIN: usize = 500;

/// The API's own type name for a designation, as a DataZone conflict message names a resource
/// before its identifier ([`name_conflict_message`]).
pub const API_TYPE_NAME_DESIGNATION: &str = "designation";

/// One stored designation of one domain.
#[derive(Debug, Clone)]
pub struct Designation {
    /// The designation's own `DesignationId`, minted by
    /// [`super::ComAmazonawsDatazoneDatazoneState::mint_id`].
    pub id: String,
    pub domain_id: String,
    pub name: String,
    pub description: Option<String>,
    /// One of the `DesignationType` members above — [`DESIGNATION_TYPE_USER_CREATED`] for
    /// every designation this store holds, because `CreateDesignation` is the only write
    /// that puts one there.
    pub designation_type: String,
    /// The Cedar permit policy exactly as the caller wrote it: the text is what
    /// `GetDesignation` reports back, so it is stored verbatim rather than re-rendered from
    /// the parse ([`designation_policy_refusal`] only decides whether it is admissible).
    pub policy: String,
    /// Whether `DeleteDesignation` is refused until an update clears it.
    pub deletion_protection: bool,
    /// The DataZone user that created it ([`super::caller_user_id`]).
    pub created_by: String,
    pub created_at_ms: i64,
    /// Moves with every update of the designation; equal to [`Self::created_at_ms`] until
    /// something updates it.
    pub last_updated_at_ms: i64,
}

impl Designation {
    /// When this designation was created, as the modelled `createdAt` timestamp.
    #[must_use]
    pub fn created_at(&self) -> ::aws_smithy_types::DateTime {
        date_time(self.created_at_ms)
    }

    /// When it last changed, as the modelled `lastUpdatedAt` timestamp — its creation until
    /// something changes it, so the member is reported from the moment the designation is
    /// stored.
    #[must_use]
    pub fn last_updated_at(&self) -> ::aws_smithy_types::DateTime {
        date_time(self.last_updated_at_ms)
    }
}

/// The designation of `domain` that already holds `name`, if one does — the designation a
/// create or a rename onto that name collides with.
///
/// A designation NAME is unique within its domain ("The name must be unique within the
/// domain", smithy_query query="operation" operation="CreateDesignation"), and both
/// `CreateDesignation` and `UpdateDesignation` model `ConflictException` (httpError 409) for
/// the collision. `except` is the designation being updated, which does not collide with
/// itself. The comparison is exact: `DesignationName` admits both cases and nothing folds
/// them. The scan is over a `BTreeMap` bounded by [`MAX_DESIGNATIONS_PER_DOMAIN`] — the trade
/// every lookup in this store makes: one rule every handler shares, rather than a second
/// index to keep in step.
#[must_use]
pub fn designation_named<'a>(
    domain: &'a Domain,
    name: &str,
    except: Option<&str>,
) -> Option<&'a Designation> {
    domain
        .designations
        .values()
        .find(|designation| designation.name == name && except.is_none_or(|id| designation.id != id))
}

/// The `ConflictException` message a create or rename onto a name another designation of the
/// same domain already holds is answered with: the service's shared
/// `Conflict with <type> <id>` sentence, with the id read off the STORE so the caller is told
/// WHICH designation it collided with.
#[must_use]
pub fn designation_name_conflict_message(designation_id: &str) -> String {
    name_conflict_message(API_TYPE_NAME_DESIGNATION, designation_id)
}

/// The action id a PERMISSION GROUP is granted by.
///
/// A designation policy grants permission GROUPS rather than single operations: each group is
/// a Cedar entity type with one group-wide action, written
/// `<PermissionGroup>::Action::"AllActions"`, and that is what a `permit` statement names. So
/// this is the action id every action such a policy permits carries; an action id naming one
/// operation of the service is not a group, and so is outside the permission groups a
/// designation can grant. Recorded behaviour: a policy permitting two groups' `AllActions` is
/// created, and the same policy with one further statement permitting a single operation of a
/// group is refused as an action outside the permission groups.
pub const PERMISSION_GROUP_ALL_ACTIONS: &str = "AllActions";

/// Why `policy` is not a designation policy, or `None` when it is one.
///
/// A designation carries "A Cedar permit policy that defines what actions designation holders
/// can perform" (smithy_query query="doc" shape="CedarDesignationPolicy"), so three things
/// have to hold of the text, and the Cedar language itself decides the first two:
///
/// * it has to BE Cedar policy text. The real parser decides that: a hand-written reading of
///   the language would admit text Cedar rejects and reject text it admits. The text is read
///   as a policy SET, so permissions written as several `permit` statements are admitted the
///   same way a single statement is; a set that states nothing at all, and one carrying a
///   template (whose slot nothing in this resource fills), are not designation policies.
/// * what it states has to be PERMITTED rather than forbidden — a `forbid` statement takes
///   permissions away instead of defining what holders may do.
/// * every action it permits has to be a PERMISSION GROUP's group-wide action
///   ([`PERMISSION_GROUP_ALL_ACTIONS`]), because a designation grants groups rather than
///   single operations; an action outside the permission groups — one naming a single
///   operation, or an unconstrained `action` that permits every action there is — is not a
///   permission this designation can carry. The group's NAME is not checked against a
///   catalogue: the model publishes none, so which groups exist is not this emulator's to
///   invent.
///
/// Shared by every handler that takes a designation policy — the create and the update both
/// accept the same member — so the two cannot drift. The text itself is stored and reported
/// verbatim; nothing here rewrites it.
#[must_use]
pub fn designation_policy_refusal(policy: &str) -> Option<String> {
    let parsed = match cedar_policy::PolicySet::from_str(policy) {
        Ok(parsed) => parsed,
        Err(error) => {
            return Some(format!(
                "policy must be Cedar policy text: {}",
                first_line(&error.to_string())
            ))
        }
    };
    if parsed.templates().next().is_some() {
        return Some("policy must be a Cedar permit policy, not a policy template".to_string());
    }
    let mut statements = 0usize;
    for statement in parsed.policies() {
        statements += 1;
        if statement.effect() == cedar_policy::Effect::Forbid {
            return Some("policy must permit, but it forbids".to_string());
        }
        let permitted = match statement.action_constraint() {
            // A bare `action` permits every action there is, which is every action outside
            // the permission groups as well, so it names no permission group to grant.
            cedar_policy::ActionConstraint::Any => {
                return Some(
                    "policy must permit only permission groups, but it permits every action"
                        .to_string(),
                )
            }
            cedar_policy::ActionConstraint::Eq(uid) => vec![uid],
            cedar_policy::ActionConstraint::In(uids) => uids,
        };
        for action in permitted {
            if action_id(&action) != PERMISSION_GROUP_ALL_ACTIONS {
                return Some(format!(
                    "policy must permit only permission groups, but it permits {action}"
                ));
            }
        }
    }
    (statements == 0).then(|| "policy must permit something, but it is empty".to_string())
}

/// The id part of an action's entity uid — `AllActions` of `Group::Action::"AllActions"`.
fn action_id(action: &cedar_policy::EntityUid) -> &str {
    <cedar_policy::EntityId as AsRef<str>>::as_ref(action.id())
}

/// The first line of a parse failure, so a refusal stays one sentence however many lines the
/// parser's own rendering spans.
fn first_line(reported: &str) -> &str {
    reported.lines().next().unwrap_or(reported).trim()
}
