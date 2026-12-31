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

use super::{date_time, name_conflict_message, name_sort_key, Domain};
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

/// The `ConflictException` message a `DeleteDesignation` is refused with while the designation
/// it addresses still has deletion protection on.
///
/// `DeleteDesignation` "fails if the designation has `deletionProtection` enabled"
/// (smithy_query query="doc" shape="DeleteDesignation"), and the member itself says the
/// protection is cleared "via UpdateDesignation" (smithy_query query="doc"
/// shape="CreateDesignationInput" member="deletionProtection"), which is the state the
/// designation has to be put in before it can be deleted. Worded the way this service words
/// the other delete a resource's own state blocks ([`super::GLOSSARY_HAS_TERMS_MESSAGE`]):
/// FIXED text naming the kind and the state alone, so nothing the caller sent and nothing
/// else from the store appears in it and two blocked deletes read identically.
pub const DESIGNATION_DELETION_PROTECTED_MESSAGE: &str =
    "Designation can't be deleted while deletion protection is enabled";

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

/// The position one designation takes in a listing of its domain's designations.
///
/// `ListDesignations` "Returns system-managed designations first, followed by user-created
/// designations sorted alphabetically by name" (smithy_query query="operation"
/// operation="ListDesignations"), so the key is the designation's KIND rank
/// ([`DESIGNATION_TYPE_MANAGED`] before everything else) and then
/// [`super::name_sort_key`]'s name-then-id key, which makes the order TOTAL: two designations
/// sharing a name each keep one stable position, so a page's token resumes after exactly one
/// of them. The separator is a NUL, which neither `DesignationType` nor `DesignationName`
/// admits, so the parts cannot run together.
#[must_use]
pub fn designation_list_key(designation: &Designation) -> String {
    let managed_first = u8::from(designation.designation_type != DESIGNATION_TYPE_MANAGED);
    format!(
        "{managed_first}\u{0}{}",
        name_sort_key(&designation.name, &designation.id)
    )
}

/// The action id a permission group's GROUP-WIDE action carries — every action of the group,
/// written `<PermissionGroup>::Action::"AllActions"`.
///
/// One admissible group action among others, not the only one: a designation policy grants
/// permission GROUPS rather than single operations, and a group is named either group-wide
/// like this or by the name of a narrower group of operations
/// ([`names_an_action_group`]).
pub const PERMISSION_GROUP_ALL_ACTIONS: &str = "AllActions";

// The catalogue [`names_an_action_group`] reads: every operation this service's model binds,
// sorted, generated at build time from this crate's own `@op` headers.
include!(concat!(
    env!("OUT_DIR"),
    "/com_amazonaws_datazone_datazone_operation_names.rs"
));

/// Whether the action id `id` names an ACTION GROUP, i.e. a permission a designation policy
/// may grant, rather than one single operation of this service.
///
/// A permission group is a Cedar entity type's group of actions — the group-wide
/// [`PERMISSION_GROUP_ALL_ACTIONS`], or a narrower named group such as the one a project's
/// membership management is grouped under — and the MEMBERS of such a group are this
/// service's own API operations. So an action id that is one of those operation names
/// ([`SERVICE_OPERATION_NAMES`]) names a single operation, which is no group and so no
/// permission a designation can carry; every other id names a group.
///
/// RECORDED behaviour: a policy permitting a named group of one entity type beside another
/// type's group-wide action is created, while the same policy with a statement naming one
/// operation of the service is refused as an action that is not a valid action group. WHICH
/// groups a deployment defines is not checked — the model publishes no catalogue of them, so
/// that is not this emulator's to invent; what is published is the service's own operations,
/// which is what a group's members are drawn from.
#[must_use]
pub fn names_an_action_group(id: &str) -> bool {
    SERVICE_OPERATION_NAMES.binary_search(&id).is_err()
}

/// What the service puts in front of the reason a designation POLICY document was rejected,
/// so a caller can tell a refusal of the policy from a refusal of another input member.
///
/// Recorded behaviour: a refused designation policy is answered
/// `Invalid designation policy: <reason>`, with the reason the policy validator's own fixed
/// sentence for the failure class ([`POLICY_ACTION_NOT_A_GROUP`] is the recorded one, its
/// neighbours below the other classes in the same form) and NOTHING taken from the request —
/// not the policy text, not the offending action, not the designation's name. So two
/// policies that fail the same way are refused with the very same sentence.
pub const DESIGNATION_POLICY_REFUSAL_PREFIX: &str = "Invalid designation policy: ";

/// What the policy validator calls itself in front of each reason, so every class of
/// designation-policy failure reads as one sentence of its report.
const POLICY_VALIDATION_ERROR: &str = "Designation policy validation error: ";

/// The reason a policy permits an action that is not a permission group's — RECORDED: a
/// policy whose `permit` names one operation of a group rather than the group is refused
/// `Invalid designation policy: Designation policy validation error: the specified action is
/// not a valid action group`. An unconstrained `action`, which permits every action outside
/// the groups as well, names no action group either, so it is this same class.
const POLICY_ACTION_NOT_A_GROUP: &str = "the specified action is not a valid action group";

/// The reason the text is not Cedar policy text at all, so there is nothing to validate.
const POLICY_NOT_CEDAR: &str = "the policy could not be parsed";

/// The reason a policy TEMPLATE is not a designation policy: its slot names a principal or
/// resource nothing in a designation fills, so it grants nothing as written.
const POLICY_IS_A_TEMPLATE: &str = "the policy must not be a policy template";

/// The reason a statement that takes permissions away is not a designation policy, which
/// says what holders MAY do.
const POLICY_FORBIDS: &str = "the policy effect must be permit";

/// The reason a policy that states nothing grants nothing.
const POLICY_IS_EMPTY: &str = "the policy must contain at least one permit statement";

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
/// * every action it permits has to name a PERMISSION GROUP ([`names_an_action_group`]),
///   because a designation grants groups rather than single operations; an action outside
///   the permission groups — one naming a single operation of this service, or an
///   unconstrained `action` that permits every action there is — is not a permission this
///   designation can carry. The group's NAME is not checked against a catalogue of groups:
///   the model publishes none, so which groups exist is not this emulator's to invent.
///
/// The refusal is the service's own sentence for the class
/// ([`DESIGNATION_POLICY_REFUSAL_PREFIX`]) and carries no value read off the request, so two
/// policies failing the same way are refused with the same words.
///
/// Shared by every handler that takes a designation policy — the create and the update both
/// accept the same member — so the two cannot drift. The text itself is stored and reported
/// verbatim; nothing here rewrites it.
#[must_use]
pub fn designation_policy_refusal(policy: &str) -> Option<String> {
    let reason = designation_policy_refusal_reason(policy)?;
    Some(format!("{DESIGNATION_POLICY_REFUSAL_PREFIX}{POLICY_VALIDATION_ERROR}{reason}"))
}

/// The validator's reason for refusing `policy`, or `None` when it is a designation policy.
/// Split out from [`designation_policy_refusal`] so no class of failure can be reported
/// without the prefix the service puts on all of them.
fn designation_policy_refusal_reason(policy: &str) -> Option<&'static str> {
    let Ok(parsed) = cedar_policy::PolicySet::from_str(policy) else {
        return Some(POLICY_NOT_CEDAR);
    };
    if parsed.templates().next().is_some() {
        return Some(POLICY_IS_A_TEMPLATE);
    }
    let mut statements = 0usize;
    for statement in parsed.policies() {
        statements += 1;
        if statement.effect() == cedar_policy::Effect::Forbid {
            return Some(POLICY_FORBIDS);
        }
        let permitted = match statement.action_constraint() {
            // A bare `action` permits every action there is, which is every action outside
            // the permission groups as well, so it names no permission group to grant.
            cedar_policy::ActionConstraint::Any => return Some(POLICY_ACTION_NOT_A_GROUP),
            cedar_policy::ActionConstraint::Eq(uid) => vec![uid],
            cedar_policy::ActionConstraint::In(uids) => uids,
        };
        if permitted
            .iter()
            .any(|action| !names_an_action_group(action_id(action)))
        {
            return Some(POLICY_ACTION_NOT_A_GROUP);
        }
    }
    (statements == 0).then_some(POLICY_IS_EMPTY)
}

/// The id part of an action's entity uid — `AllActions` of `Group::Action::"AllActions"`.
fn action_id(action: &cedar_policy::EntityUid) -> &str {
    <cedar_policy::EntityId as AsRef<str>>::as_ref(action.id())
}
