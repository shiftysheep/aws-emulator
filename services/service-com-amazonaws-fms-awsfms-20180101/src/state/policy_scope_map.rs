// SPDX-License-Identifier: CC0-1.0

//! The reading of a policy's `CustomerPolicyScopeMap` — its `IncludeMap` and its
//! `ExcludeMap` — as the ACCOUNTS that map names.
//!
//! A `CustomerPolicyScopeMap` is keyed by `CustomerPolicyScopeIdType`, whose two
//! values are the two ways a scope names accounts, and the model states what each
//! key means (`smithy_query(query="doc", shape="com.amazonaws.fms#Policy",
//! member="IncludeMap")`, and the identical sentences on `Policy$ExcludeMap`):
//!
//! * "Specify account IDs by setting the key to `ACCOUNT`"
//!   ([`super::SCOPE_ID_TYPE_ACCOUNT`]) — the values ARE account ids;
//! * "Specify OUs by setting the key to `ORG_UNIT`" ([`SCOPE_ID_TYPE_ORG_UNIT`]),
//!   and "specifying an OU is the equivalent of specifying all accounts in the OU
//!   and in any of its child OUs, including any child OUs and accounts that are
//!   added at a later time" — the values are organizational-unit ids, and the
//!   accounts they name are the ones the organization holds in those units;
//! * "Specify accounts and OUs together in a single map, separated with a comma"
//!   — so a map carrying both keys names the accounts of both.
//!
//! Which units of the caller's organization hold which of its accounts is AWS
//! Organizations' own state, read THERE
//! ([`super::caller_organization_account_units`]) exactly as the organization's
//! roster and its management account already are, so an `ORG_UNIT` key is
//! resolved against the hierarchy that service holds rather than guessed at here.
//! A unit that hierarchy does not hold — or a value that is no unit id at all,
//! since a `CustomerPolicyScopeId` is a free-form string — holds no account there
//! and so names none.
//!
//! One place, so the two maps and every surface that resolves a policy's scope
//! read a scope map the same way.

use std::collections::{BTreeSet, HashMap};

use super::{is_account_id, AccountOrganizationalUnits, SCOPE_ID_TYPE_ACCOUNT};

/// The `CustomerPolicyScopeIdType` key under which a policy's `IncludeMap` /
/// `ExcludeMap` holds ORGANIZATIONAL UNIT ids ("Specify OUs by setting the key to
/// `ORG_UNIT`"). One of
/// [`crate::ops::types::CUSTOMER_POLICY_SCOPE_ID_TYPE_VALUES`], the other being
/// [`SCOPE_ID_TYPE_ACCOUNT`].
pub const SCOPE_ID_TYPE_ORG_UNIT: &str = "ORG_UNIT";

/// The accounts the scope map `map` names, or none when it names no account.
///
/// The union of what its two keys name, which is what the model's "specify
/// accounts and OUs together in a single map" says such a map scopes:
///
/// * under [`SCOPE_ID_TYPE_ACCOUNT`], the values that ARE account ids (the
///   model's `AWSAccountId`, [`is_account_id`]) — a `CustomerPolicyScopeId` is a
///   free-form string, so a value that is not an account id names no account;
/// * under [`SCOPE_ID_TYPE_ORG_UNIT`], every account the organization holds in
///   one of the units named, in that unit or in any of its child units
///   ([`AccountOrganizationalUnits::accounts_in`]).
///
/// `organizational_units` is the hierarchy AWS Organizations holds the
/// organization's accounts in ([`super::caller_organization_account_units`]),
/// read by the handler BEFORE this store's guard is taken.
///
/// A `BTreeSet` so the order is total and an account named by both keys is one
/// account.
pub fn scope_map_accounts(
    map: Option<&HashMap<String, Vec<String>>>,
    organizational_units: &AccountOrganizationalUnits,
) -> BTreeSet<String> {
    let Some(map) = map else {
        return BTreeSet::new();
    };
    let mut accounts: BTreeSet<String> = map
        .get(SCOPE_ID_TYPE_ACCOUNT)
        .map(|scoped| {
            scoped
                .iter()
                .filter(|id| is_account_id(id))
                .map(String::clone)
                .collect()
        })
        .unwrap_or_default();
    if let Some(units) = map.get(SCOPE_ID_TYPE_ORG_UNIT) {
        accounts.extend(organizational_units.accounts_in(units));
    }
    accounts
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// The organization's hierarchy under test: one unit holding one account, a
    /// CHILD unit of it holding another (so the unit above is on that account's
    /// path), and an account the organization holds under no unit at all.
    const UNIT: &str = "ou-abc1-11111111";
    const CHILD_UNIT: &str = "ou-abc1-22222222";
    const OTHER_UNIT: &str = "ou-abc1-99999999";
    const IN_UNIT: &str = "111111111111";
    const IN_CHILD_UNIT: &str = "222222222222";
    const IN_NO_UNIT: &str = "333333333333";

    /// That hierarchy, as [`super::super::caller_organization_account_units`]
    /// reports it: one entry per account, carrying every unit on its path.
    fn hierarchy() -> AccountOrganizationalUnits {
        AccountOrganizationalUnits::new(BTreeMap::from([
            (IN_UNIT.to_string(), BTreeSet::from([UNIT.to_string()])),
            (
                IN_CHILD_UNIT.to_string(),
                BTreeSet::from([UNIT.to_string(), CHILD_UNIT.to_string()]),
            ),
            (IN_NO_UNIT.to_string(), BTreeSet::new()),
        ]))
    }

    /// The shape the generated `Policy` models a `CustomerPolicyScopeMap` as,
    /// named so a row of the table below reads as that map rather than as a bare
    /// `HashMap`.
    type ScopeMap = HashMap<String, Vec<String>>;

    /// One row: the case, the scope map, and the accounts it names.
    type Row = (&'static str, ScopeMap, &'static [&'static str]);

    /// A scope map from its two keys.
    fn map(accounts: &[&str], units: &[&str]) -> ScopeMap {
        let mut map = HashMap::new();
        if !accounts.is_empty() {
            map.insert(
                SCOPE_ID_TYPE_ACCOUNT.to_string(),
                accounts.iter().map(|id| (*id).to_string()).collect(),
            );
        }
        if !units.is_empty() {
            map.insert(
                SCOPE_ID_TYPE_ORG_UNIT.to_string(),
                units.iter().map(|id| (*id).to_string()).collect(),
            );
        }
        map
    }

    /// The rule over the class of scope maps: every form of the two keys crossed
    /// with where the organization holds the accounts.
    #[test]
    fn a_scope_map_names_the_accounts_of_both_its_keys() {
        let units = hierarchy();
        let rows: &[Row] = &[
            ("no key at all", ScopeMap::new(), &[]),
            ("accounts only", map(&[IN_NO_UNIT], &[]), &[IN_NO_UNIT]),
            (
                "a unit, holding one account directly",
                map(&[], &[CHILD_UNIT]),
                &[IN_CHILD_UNIT],
            ),
            (
                // "Specifying an OU is the equivalent of specifying all accounts
                // in the OU and in any of its child OUs."
                "a unit with a child unit under it",
                map(&[], &[UNIT]),
                &[IN_UNIT, IN_CHILD_UNIT],
            ),
            (
                "a unit the organization holds no account in",
                map(&[], &[OTHER_UNIT]),
                &[],
            ),
            (
                "a value that is no unit of this organization",
                map(&[], &["not-an-ou-id"]),
                &[],
            ),
            (
                // "Specify accounts and OUs together in a single map."
                "both keys",
                map(&[IN_NO_UNIT], &[CHILD_UNIT]),
                &[IN_CHILD_UNIT, IN_NO_UNIT],
            ),
            (
                "both keys naming the same account",
                map(&[IN_UNIT], &[UNIT]),
                &[IN_UNIT, IN_CHILD_UNIT],
            ),
            (
                "an account value that is not an account id",
                map(&["not-an-account-id", IN_NO_UNIT], &[]),
                &[IN_NO_UNIT],
            ),
            ("empty id lists", map(&[], &[]), &[]),
        ];

        for (case, scope_map, expected) in rows {
            let got = scope_map_accounts(Some(scope_map), &units);
            let expected: BTreeSet<String> =
                expected.iter().map(|id| (*id).to_string()).collect();
            assert_eq!(
                got, expected,
                "case {case:?}: expected the map to name {expected:?}, got {got:?}"
            );
        }

        let got = scope_map_accounts(None, &units);
        assert!(
            got.is_empty(),
            "case \"no map at all\": expected no account, got {got:?}"
        );
    }

    /// With no hierarchy to read — the stance
    /// [`super::super::caller_organization_account_units`] takes where there is
    /// no organization this caller can read one for — an `ORG_UNIT` key names no
    /// account, while the `ACCOUNT` key beside it still names its own.
    #[test]
    fn with_no_hierarchy_an_org_unit_key_names_no_account() {
        let units = AccountOrganizationalUnits::default();
        let got = scope_map_accounts(Some(&map(&[IN_NO_UNIT], &[UNIT])), &units);
        assert_eq!(
            got,
            BTreeSet::from([IN_NO_UNIT.to_string()]),
            "expected only the account the ACCOUNT key names, got {got:?}"
        );
    }
}
