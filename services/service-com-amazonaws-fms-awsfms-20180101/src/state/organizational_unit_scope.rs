// SPDX-License-Identifier: CC0-1.0

//! The ORGANIZATIONAL UNIT half of an administrative scope: which organizational
//! units of the caller's organization hold which of its accounts, and which
//! accounts an `AdminScope` that configures organizational units therefore
//! grants.
//!
//! `AdminScope$OrganizationalUnitScope` "defines the Organizations organizational
//! units (OUs) that the specified Firewall Manager administrator can apply
//! policies to", so — exactly like the `AccountScope` beside it — it grants
//! ACCOUNTS: the accounts the organization holds in the units it covers. Which
//! units hold which accounts is AWS Organizations' own state, so it is read
//! THERE ([`caller_organization_account_units`], out of the same shared engine
//! this crate already reads the organization's roster
//! ([`super::caller_organization_accounts`]) and its management account
//! ([`super::organization_management_account`]) from) rather than guessed at
//! here.
//!
//! An organizational unit holds the accounts in it AND in any of its child
//! units, so the units that hold one account are every unit on that account's
//! path from the organization's root.
//!
//! LOCK ORDER: as [`super::caller_organization_accounts`] — the read takes the
//! Organizations store's lock and hands back an owned value, so it is made with
//! NO Firewall Manager store guard held.

use std::collections::{BTreeMap, BTreeSet};

use ::service_com_amazonaws_organizations_awsorganizationsv20161128::state as organizations;

use crate::ops::types::AdminScope;

/// The organizational units the caller's organization holds each of its accounts
/// in.
///
/// One entry per account AWS Organizations records somewhere in that
/// organization's hierarchy, carrying every organizational unit on the account's
/// path from the organization's root: the unit the account sits in and each unit
/// above that one, because a unit holds the accounts in it and in any of its
/// child units.
#[derive(Debug, Clone, Default)]
pub struct AccountOrganizationalUnits(BTreeMap<String, Vec<String>>);

impl AccountOrganizationalUnits {
    /// The hierarchy as a map of account id to the organizational units holding
    /// that account.
    pub fn new(units: BTreeMap<String, BTreeSet<String>>) -> Self {
        Self(
            units
                .into_iter()
                .map(|(account, holding)| (account, holding.into_iter().collect()))
                .collect(),
        )
    }

    /// The organizational units the organization holds `account_id` in, in id
    /// order.
    ///
    /// EMPTY for an account the organization holds under no organizational unit
    /// at all — one directly under its root — and for an account whose placement
    /// is not state this caller can read, which is the same "nothing is known
    /// here" [`caller_organization_account_units`] answers with.
    pub fn of(&self, account_id: &str) -> &[String] {
        self.0
            .get(account_id)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    /// The accounts the organization holds in ANY of `units`, in account-id
    /// order.
    ///
    /// A unit holds the accounts in it and in any of its child units, which is
    /// what carrying every unit on an account's path makes a key lookup: an
    /// account is held by a named unit exactly when that unit is on its path.
    /// EMPTY for a value that names no unit of this organization — a scope map's
    /// `CustomerPolicyScopeId` is a free-form string — and where there is no
    /// hierarchy this caller can read at all.
    pub fn accounts_in(&self, units: &[String]) -> BTreeSet<String> {
        self.0
            .iter()
            .filter(|(_, holding)| {
                holding
                    .iter()
                    .any(|unit| units.iter().any(|named| named == unit))
            })
            .map(|(account, _)| account.clone())
            .collect()
    }
}

/// Every account AWS Organizations records in the hierarchy of the organization
/// the CALLING account belongs to, with the organizational units that hold it.
///
/// Empty — "nothing is known", the stance [`super::caller_organization_accounts`]
/// takes with a `None` roster — when there is no hierarchy this caller can read:
/// no Organizations control plane on this engine, no organization recorded for
/// the caller at all, or an organization ANOTHER account manages, whose
/// hierarchy is not state a member account can read.
pub fn caller_organization_account_units<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> AccountOrganizationalUnits {
    let Some(state) = organizations::service_state(engine) else {
        return AccountOrganizationalUnits::default();
    };
    let store = state.lock();
    let manages = store.caller_organization().is_some_and(|organization| {
        store
            .organization
            .as_ref()
            .is_some_and(|managed| managed.id == organization.id)
    });
    if !manages {
        return AccountOrganizationalUnits::default();
    }
    // The accounts that organization holds in its hierarchy are the ACCOUNT
    // children of its root and of its units, the same parent -> child edges a
    // listing of a parent's children pages over.
    let accounts: BTreeSet<String> = store
        .children
        .values()
        .flatten()
        .filter(|child| child.child_type == organizations::CHILD_TYPE_ACCOUNT)
        .map(|child| child.id.clone())
        .collect();
    let mut units: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for account in accounts {
        // "The paths in the organization where the account exists" carry the
        // organization, its root and then each organizational unit above the
        // account, so the units holding it are the path segments that are unit
        // ids.
        let mut holding = BTreeSet::new();
        for path in store.account_paths(&account) {
            holding.extend(
                path.split('/')
                    .filter(|segment| segment.starts_with(organizations::ORGANIZATIONAL_UNIT_ID_PREFIX))
                    .map(str::to_string),
            );
        }
        units.insert(account, holding);
    }
    AccountOrganizationalUnits::new(units)
}

/// Whether an administrator holding `scope` may apply policies to an account the
/// organization holds in `organizational_units`.
///
/// `OrganizationalUnitScope`'s own documented reading, in one place so no reader
/// re-derives it, and the counterpart of the `AccountScope` half
/// [`super::admin_scope_manages_account`] reads beside it:
///
/// * `AllOrganizationalUnitsEnabled` "indicates if the administrator can apply
///   policies to all OUs within an organization. If true, the administrator can
///   manage all OUs within the organization" — a wholesale grant that names no
///   unit, so it leaves no account of the organization out;
/// * otherwise the listed `OrganizationalUnits` decide, as that member documents:
///   with `ExcludeSpecifiedOrganizationalUnits` set "the Firewall Manager
///   administrator can apply policies to all OUs in the organization except for
///   the OUs in this list", and without it "the Firewall Manager administrator
///   can only apply policies to the OUs in this list".
///
/// An administrator whose scope configures no `OrganizationalUnitScope` at all
/// has been granted no organizational unit, so it covers none — the stance the
/// account, policy-type and Region halves of an `AdminScope` all take.
pub fn admin_scope_manages_organizational_units(
    scope: &AdminScope,
    organizational_units: &[String],
) -> bool {
    let Some(unit_scope) = scope.organizational_unit_scope.as_ref() else {
        return false;
    };
    if unit_scope.all_organizational_units_enabled {
        return true;
    }
    let listed = unit_scope
        .organizational_units
        .as_deref()
        .unwrap_or_default();
    let within = organizational_units
        .iter()
        .any(|unit| listed.iter().any(|named| named == unit));
    if unit_scope.exclude_specified_organizational_units {
        !within
    } else {
        within
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{AccountScope, OrganizationalUnitScope};
    use crate::state::{admin_scope_manages_account, default_admin_scope};

    /// An account id of the form the model's `AWSAccountId` takes.
    const ACCOUNT: &str = "222233334444";

    /// The organizational unit the account under test sits in, and the unit
    /// above it: AWS Organizations' own `ou-<root suffix>-<suffix>` form.
    const UNIT: &str = "ou-abc1-11111111";
    const PARENT_UNIT: &str = "ou-abc1-00000000";
    /// A unit the account under test sits in neither.
    const OTHER_UNIT: &str = "ou-abc1-99999999";

    /// An `AdminScope` carrying `unit_scope` and nothing else, so a row below
    /// reads the organizational-unit half alone.
    fn unit_only(unit_scope: Option<OrganizationalUnitScope>) -> AdminScope {
        AdminScope {
            account_scope: None,
            organizational_unit_scope: unit_scope,
            region_scope: None,
            policy_type_scope: None,
        }
    }

    /// An `OrganizationalUnitScope` from its three members.
    fn unit_scope(all: bool, listed: &[&str], exclude: bool) -> OrganizationalUnitScope {
        OrganizationalUnitScope {
            organizational_units: Some(listed.iter().map(|unit| (*unit).to_string()).collect()),
            all_organizational_units_enabled: all,
            exclude_specified_organizational_units: exclude,
        }
    }

    /// The units an account sits in, as the hierarchy reports them.
    fn holding(units: &[&str]) -> Vec<String> {
        units.iter().map(|unit| (*unit).to_string()).collect()
    }

    /// The rule over the class it ranges over: every form the model gives an
    /// `OrganizationalUnitScope`, crossed with where the organization holds the
    /// account — in the listed unit, in a CHILD of it (so the unit above is on
    /// its path), in another unit, and in no unit at all.
    #[test]
    fn an_organizational_unit_scope_grants_the_accounts_the_units_it_covers_hold() {
        let rows: &[(&str, AdminScope, Vec<String>, bool)] = &[
            (
                "all units, account in a unit",
                unit_only(Some(unit_scope(true, &[], false))),
                holding(&[UNIT]),
                true,
            ),
            (
                "all units, account in no unit",
                unit_only(Some(unit_scope(true, &[], false))),
                holding(&[]),
                true,
            ),
            (
                "the account's own unit listed",
                unit_only(Some(unit_scope(false, &[UNIT], false))),
                holding(&[UNIT]),
                true,
            ),
            (
                "the unit above the account's listed",
                unit_only(Some(unit_scope(false, &[PARENT_UNIT], false))),
                holding(&[PARENT_UNIT, UNIT]),
                true,
            ),
            (
                "another unit listed",
                unit_only(Some(unit_scope(false, &[OTHER_UNIT], false))),
                holding(&[UNIT]),
                false,
            ),
            (
                "a unit listed, account in no unit",
                unit_only(Some(unit_scope(false, &[UNIT], false))),
                holding(&[]),
                false,
            ),
            (
                "the account's own unit excluded",
                unit_only(Some(unit_scope(false, &[UNIT], true))),
                holding(&[UNIT]),
                false,
            ),
            (
                "the unit above the account's excluded",
                unit_only(Some(unit_scope(false, &[PARENT_UNIT], true))),
                holding(&[PARENT_UNIT, UNIT]),
                false,
            ),
            (
                "another unit excluded",
                unit_only(Some(unit_scope(false, &[OTHER_UNIT], true))),
                holding(&[UNIT]),
                true,
            ),
            (
                "another unit excluded, account in no unit",
                unit_only(Some(unit_scope(false, &[OTHER_UNIT], true))),
                holding(&[]),
                true,
            ),
            (
                "no organizational unit scope at all",
                unit_only(None),
                holding(&[UNIT]),
                false,
            ),
        ];

        for (case, scope, units, granted) in rows {
            let got = admin_scope_manages_organizational_units(scope, units);
            assert_eq!(
                got, *granted,
                "case {case:?}: expected the scope to grant an account held in {units:?} \
                 {granted}, got {got}"
            );
        }
    }

    /// The two members of an `AdminScope` that grant accounts are INDEPENDENT
    /// grants, so the one predicate every reader of an administrative scope asks
    /// answers for an account either of them covers — and the default
    /// administrator's scope, which grants everything each of them can grant,
    /// covers an account wherever the organization holds it.
    #[test]
    fn either_account_granting_member_of_an_admin_scope_grants_the_account() {
        let in_a_unit = AccountOrganizationalUnits::new(BTreeMap::from([(
            ACCOUNT.to_string(),
            BTreeSet::from([UNIT.to_string()]),
        )]));
        let in_no_unit = AccountOrganizationalUnits::default();

        let account_only = AdminScope {
            account_scope: Some(AccountScope {
                accounts: Some(vec![ACCOUNT.to_string()]),
                all_accounts_enabled: false,
                exclude_specified_accounts: false,
            }),
            organizational_unit_scope: None,
            region_scope: None,
            policy_type_scope: None,
        };
        let unit_only_scope = unit_only(Some(unit_scope(false, &[UNIT], false)));
        let excluded_account_in_the_unit = AdminScope {
            account_scope: Some(AccountScope {
                accounts: Some(vec![ACCOUNT.to_string()]),
                all_accounts_enabled: false,
                exclude_specified_accounts: true,
            }),
            organizational_unit_scope: Some(unit_scope(false, &[UNIT], false)),
            region_scope: None,
            policy_type_scope: None,
        };
        let neither = unit_only(None);

        let rows: &[(&str, &AdminScope, &AccountOrganizationalUnits, bool)] = &[
            ("the account half alone", &account_only, &in_no_unit, true),
            (
                "the unit half alone, the account in that unit",
                &unit_only_scope,
                &in_a_unit,
                true,
            ),
            (
                "the unit half alone, the account in no unit",
                &unit_only_scope,
                &in_no_unit,
                false,
            ),
            (
                "the account excluded but its unit granted",
                &excluded_account_in_the_unit,
                &in_a_unit,
                true,
            ),
            ("neither half configured", &neither, &in_a_unit, false),
            (
                "the default administrator, the account in a unit",
                &default_admin_scope(),
                &in_a_unit,
                true,
            ),
            (
                "the default administrator, the account in no unit",
                &default_admin_scope(),
                &in_no_unit,
                true,
            ),
        ];

        for (case, scope, units, manages) in rows {
            let got = admin_scope_manages_account(scope, ACCOUNT, units);
            assert_eq!(
                got, *manages,
                "case {case:?}: expected the scope to manage account {ACCOUNT} {manages}, got \
                 {got}"
            );
        }
    }
}
