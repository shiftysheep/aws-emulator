// SPDX-License-Identifier: CC0-1.0

//! The service-linked roles an account HOLDS from the moment it is created.
//!
//! An Amazon Web Services account does not come into existence with an empty set of IAM
//! roles: AWS itself creates the service-linked roles its account-wide tooling needs
//! before the account has made a single request, so the first role enumeration an account
//! ever answers already reports them. Two services create theirs that way — AWS Support
//! ("AWS Support creates the AWSServiceRoleForSupport role when you create your Amazon Web
//! Services account", "Using service-linked roles for AWS Support", AWS Support User Guide)
//! and Trusted Advisor ("AWSServiceRoleForTrustedAdvisor … is created when you create your
//! Amazon Web Services account", "Using service-linked roles for Trusted Advisor", AWS
//! Support User Guide) — which is why `iam list-roles` in a brand-new account reports those
//! two roles and nothing else.
//!
//! They are held as the account's OWN records, in the same collections a created role lands
//! in, so every reader of the account's roles — the listings, the account summary, the
//! authorization-details report, a role's attached policies — reports them from the one
//! place the account's roles live rather than from a second derivation beside it. Each
//! record is the one [`account_creation_role`] builds from the catalog row: a stable id
//! keyed to that row and the fixed `CreateDate` a record nothing in this account created
//! carries.
//!
//! These are the ONLY roles an account starts out holding. The service-linked role of
//! every other service comes into existence when that service provisions it — through
//! `CreateServiceLinkedRole` — so until then IAM holds no role under its published name
//! and reports none.

#[allow(unused_imports)]
use super::*;

/// The service principals whose service-linked role AWS creates WITH the account, each a
/// row of [`PUBLISHED_SERVICE_LINKED_ROLE_NAMES`] — the catalog that names the role AWS
/// publishes for the principal and, through [`service_linked_role_policy`], the policy that
/// service controls it through.
///
/// Source: the "Using service-linked roles" page of each of those two services' own user
/// guide, which says the role is created when the account is created rather than on first
/// use of the service. A service whose role is created when its own first resource is
/// created is NOT here: an account that has never used that service holds no record of its
/// role, and a read of that name answers `NoSuchEntity` until the role is created.
pub const ACCOUNT_CREATION_SERVICE_LINKED_ROLE_PRINCIPALS: &[&str] =
    &["support.amazonaws.com", "trustedadvisor.amazonaws.com"];

/// The names AWS publishes for the roles it creates with the account
/// ([`ACCOUNT_CREATION_SERVICE_LINKED_ROLE_PRINCIPALS`]), in the order the account
/// enumerates its roles: ascending by the case-folded name, which is the key its role store
/// is ordered on.
///
/// The one derivation of that set, so a reader of the account's roles and anything checking
/// what it reports resolve the same names from the same catalogs.
pub fn account_creation_role_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = ACCOUNT_CREATION_SERVICE_LINKED_ROLE_PRINCIPALS
        .iter()
        .filter_map(|principal| published_service_linked_role_name(principal))
        .collect();
    names.sort_by_key(|name| name_key(name));
    names
}

/// The roles AWS provisions WITH the account, as the account holds them: the record of each
/// principal in [`ACCOUNT_CREATION_SERVICE_LINKED_ROLE_PRINCIPALS`], under the name AWS
/// publishes for it, carrying the policy that service controls the role through.
///
/// Called once, by [`ComAmazonawsIamAwsidentitymanagementv20100508State::default`], on the
/// account with nothing in it; the `RoleId` of each record comes from the catalog row rather
/// than from this store's counter, so holding them leaves the id a created role is minted
/// next exactly where it was.
pub(crate) fn hold_account_creation_roles(
    account: &mut ComAmazonawsIamAwsidentitymanagementv20100508State,
) {
    for service_principal in ACCOUNT_CREATION_SERVICE_LINKED_ROLE_PRINCIPALS {
        // Both the role and its policy are resolved against the published catalogs rather
        // than spelled out again here, so a row of either one cannot drift from the record
        // a read of that role reports.
        let Some(published_name) = published_service_linked_role_name(service_principal) else {
            continue;
        };
        let Some(role) = account_creation_role(published_name) else {
            continue;
        };
        account.roles.insert(name_key(published_name), role);
        // "The service controls the attached policies" (`CreateServiceLinkedRole`): the role
        // AWS created for the service carries the policy AWS files for that service, the
        // same attachment a role created for the principal comes into existence with
        // ([`insert_service_linked_role`]).
        if let Some(policy) = service_linked_role_policy(service_principal) {
            account
                .role_attached_policies
                .entry(name_key(published_name))
                .or_default()
                .insert(policy.arn());
        }
    }
}

/// The record of the service-linked role AWS creates WITH the account for the service
/// `role_name` names, or `None` when no service publishes that name.
///
/// A service-linked role is "predefined by the service" and controlled by it rather than
/// by the account ("to attach a policy to this service-linked role, you must make the
/// request using the Amazon Web Services service that depends on this role",
/// `CreateServiceLinkedRole`), so every member of the record follows from the catalog row
/// alone: the path and trust policy of the service principal, the ARN of that path and
/// name, an id keyed to the row ([`account_creation_role_id`]) and the fixed `CreateDate`
/// a record nothing in this account created carries
/// ([`ACCOUNT_BOOTSTRAP_CREATE_MILLIS`]).
///
/// Called ONLY by [`hold_account_creation_roles`], for the few principals whose role AWS
/// creates with the account ([`ACCOUNT_CREATION_SERVICE_LINKED_ROLE_PRINCIPALS`]). Every
/// OTHER row of the catalog names a role that does not exist until the service provisions
/// it (`CreateServiceLinkedRole`, [`insert_service_linked_role`]): the account holds
/// nothing under that name until then, so every read of it answers `NoSuchEntity` and
/// nothing derives a record for it.
fn account_creation_role(role_name: &str) -> Option<Role> {
    let (row, service_principal, published_name) = published_service_linked_role(role_name)?;
    let path = service_linked_role_path(service_principal);
    Some(Role {
        arn: role_arn(&path, published_name),
        role_id: account_creation_role_id(row),
        create_date: ::aws_smithy_types::DateTime::from_millis(ACCOUNT_BOOTSTRAP_CREATE_MILLIS),
        // The service that the role is linked to is the one that can assume it.
        assume_role_policy_document: Some(service_linked_role_trust_policy(service_principal)),
        // A role AWS created with the account carries no description of the account's, no
        // permissions boundary and no tags of its own, and nothing in this account has
        // assumed it, so there is no last-used activity to report.
        description: None,
        max_session_duration: Some(DEFAULT_MAX_SESSION_DURATION_SECONDS),
        // Such a role configures no sign-in session duration either, and a service-linked
        // role's cannot be set (`UpdateRole$MaxSigninSessionDuration`).
        max_signin_session_duration: None,
        permissions_boundary: None,
        tags: None,
        role_last_used: None,
        // Only a role created from a role template carries one
        // (`smithy_query(query="shape", shape="Role")`), which this is not.
        source_role_template: None,
        role_name: published_name.to_string(),
        path,
    })
}

/// The `RoleId` of the account-creation role at position `row` of
/// [`PUBLISHED_SERVICE_LINKED_ROLE_NAMES`]: an id minted by [`unique_id`], this crate's
/// one id minter, from the ROW rather than from a counter.
///
/// Keying it to the row is what leaves the id a created role is minted next exactly where
/// it was, and it is distinct per role, since [`unique_id`] is injective in the position
/// it is given. The position is offset by [`ACCOUNT_CREATION_ROLE_ID_BASE`], past every
/// value [`ComAmazonawsIamAwsidentitymanagementv20100508State::role_id_seq`] can reach, so
/// such a role's id can never collide with one minted for a created role.
fn account_creation_role_id(row: usize) -> String {
    unique_id(ROLE_ID_PREFIX, ACCOUNT_CREATION_ROLE_ID_BASE + row as u64)
}

/// Where the id positions of the account-creation roles start: the top half of the `u64`
/// range.
///
/// [`ComAmazonawsIamAwsidentitymanagementv20100508State::role_id_seq`] starts at zero
/// and is bumped once per created role, so it cannot reach this base, and the
/// catalog's length cannot carry a row past the range — which is what makes the two
/// id spaces disjoint by construction.
const ACCOUNT_CREATION_ROLE_ID_BASE: u64 = 1 << 63;
